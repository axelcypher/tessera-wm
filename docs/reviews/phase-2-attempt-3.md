# Review Phase 2 – Konfiguration, IPC, Common, CLI (Versuch 3)
**Note: 8.4 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Versuch 3 behebt alle 17 Befunde aus Versuch 2 (M1–M4, N1–N13), drei davon mit kleinen Restlücken. Jeder Fix ist mit Regressionstests abgesichert. Die vier Crates haben jetzt 273 Tests (Versuch 2: 196). Die wichtigsten Änderungen:
- **Policy fail-closed:** `load_from_with_fallback` (`crates/config/src/load.rs:871-940`) lässt Kaputtes weg, hält die Policy aber durchsetzbar:
  - Eine Policy mit ungültigen Werten sperrt ihre Schlüssel auf den Wert unterhalb der Benutzerdatei.
  - Eine syntaktisch unlesbare Policy sperrt alles (`"*"`) und lässt die Benutzerdatei weg.
  - Unbekannte Schlüssel in Maschinendateien sind Warnungen statt Fehler (Vorwärtskompatibilität).

  Meine Property-Tests (je 5 000 Fälle, Release) finden in dieser Kernlogik keinen Fehler.
- **Vertrauensprüfung vor dem Lesen:** `read_machine_file` (`load.rs:636-660`) prüft die Rechte zuerst. Das MSI legt `C:\ProgramData\Tessera` mit einer korrekten SDDL an.
- **Laufzeitsperren:** `settings_changed_by` (`policy.rs:44-144`) ist ein erschöpfendes `match` über alle 103 Befehle. Ein Test gleicht es mit der Befehlstabelle ab, und die Tabelle in `configuration.md` wird daraus generiert und geprüft.
- **whkd:** Anwendungsnamen werden jetzt auch mit der FileDescription verglichen (Daemon liest die Versionsressource, mit Cache). `.pause_hook` und `$wshell` werden übernommen und im Bericht gemeldet.
- **CLI:** endet bei geschlossener Pipe still, `log --app`, Tippfehler-Vorschläge auch für Unterbefehle, eine aus clap generierte `docs/cli.md`.
- **IPC und Prozessstart:** Ausweichname bei Pipe-Squatting, Client-Timeout-Race behoben, ein erhöhter Daemon startet Programme unelevated über die Shell.
- **Prüfungen:** clippy, rustdoc und fmt sind auf Linux und Windows (gnu) ohne Befund.

Für „enterprise level, bug proof“ reicht es noch nicht. Ich habe **2 neue mittlere Befunde** gefunden, beide im Kern des Policy-Versprechens und beide mit fehlschlagenden Tests belegt:
- **M1:** Werte pro Workspace in der Benutzerdatei (`layout`, Paddings, eigene `[[monitors]]`-Workspaces) umgehen gesperrte globale Werte (`layout.default`, `layout.*_padding`, `general.default_workspaces`). Die gleichwertigen Laufzeitbefehle werden dagegen abgelehnt. Der Hot-Reload wendet die Dateiänderung sofort an, ohne Warnung.
- **M2:** Eine geschützte Policy, die Benutzer nicht lesen dürfen, gilt als „nicht geschützt“ und wird ignoriert (fail-open). Die Doku verspricht für „unreadable“ ausdrücklich fail-closed. Ist das Maschinenverzeichnis nicht einsehbar, ist zusätzlich der Hot-Reload auch der Benutzerdatei abgeschaltet.

Dazu kommen 10 niedrige Befunde (7 bestätigt, 3 vermutet):
- Hot-Reload ohne Fail-closed;
- bei einem Konflikt zwischen Policy und Benutzerdatei wird die ganze Benutzerdatei verworfen;
- TOCTOU zwischen Prüfung und Lesen der Maschinendateien;
- ein unbekannter Schlüssel erweitert eine Policy-Regel;
- zwei whkd-Details;
- `migrate` gibt einer defekten Policy nicht die Schuld;
- eine Lücke beim IPC-Ausweichnamen;
- der FX-Dienst liegt außerhalb der Policy;
- beim unelevated Start wird die Shell nicht geprüft.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.0 | Alle Befunde aus Versuch 2 sind behoben. Die Fail-closed-Kernlogik hält zwei Property-Tests mit je 5 000 Fällen stand, ebenso die präzise Entfernung unbekannter Schlüssel (13 Fundorte, auch Inline-Tabellen, Punkt-Schlüssel und handgeschriebene Deserializer). Abzug für 2 neue mittlere Befunde zur Durchsetzung der Policy (M1 Umgehung, M2 fail-open) und 10 niedrige, davon 4 rund um Policy und Maschinendateien. |
| Feature-Vollständigkeit | 20 % | 8.7 | Neu: FileDescription-Matching, `.pause_hook`, `$wshell`, Vorwärtskompatibilität der Maschinendateien, `[policy] append` mit Laufzeitschutz, `log --app`, CLI-Referenz, Ausweichname für die Pipe, unelevated Start, geschützter Maschinenordner im MSI. Es fehlen weiter Base16-Themes (nur gemeldet) und die Einbindung des FX-Dienstes in die Policy (N9). |
| Testqualität & Abdeckung | 15 % | 8.5 | 273 Tests in den vier Crates (+77), dazu `policy_tests.rs` im Daemon. Gut: der Klassifikationstest gegen die Befehlstabelle, die generierte und geprüfte Doku-Tabelle, Regressionssuiten beider Reviews, CLI-Binärtests. Lücken: keine Tests für Workspace-Overrides gegen Sperren, unlesbare Policy, Hot-Reload mit neuer Policy und Konflikte. Die Windows-Pfade (Pipe-Ausweichname, unelevated Start, echte ACL-Auswertung) sind nur als reine Funktionen getestet. |
| Performance / geringe Last | 10 % | 8.5 | Typische Konfigurationen laden in wenigen ms. Extremfall (Release): 1 000 Policy-Regeln + 600 Regex-Benutzerregeln laden in 293 ms, mit 63 unbekannten Schlüsseln in 463 ms (jeder unbekannte Schlüssel kostet einen Neu-Parse). Der Fallback mit semantisch defekter Policy braucht 1,08 s (mehrere validierte Kandidaten). FileDescriptions sind gecacht (256 Einträge). |
| Codequalität | 10 % | 8.8 | clippy `-D warnings` ist auf Linux und Windows (gnu, alle Targets) sauber, ebenso rustdoc `-D warnings` auf beiden Targets und `fmt`. Erschöpfendes `match` statt Liste, gut kommentierte Fallback-Kandidaten, SAFETY-Kommentare im neuen unsafe-Code (Attributliste, `CreateProcessW`, `VerQueryValueW`, `BCryptGenRandom`). Abzug für verbliebene Heuristiken (`raw.contains("whkd")`) und die Asymmetrie Server/Client beim Ausweichnamen. |
| Dokumentation | 10 % | 8.4 | Neu: CLI-Referenz aus clap, Sperrtabelle aus dem Code, Fallback-Tabelle, Abschnitt „Running elevated“, IPC-Squatting mit PowerShell-Beispiel. Ungenau: README „a policy whose settings users cannot change in their file“ und „every command is classified“ (M1, N9), Zeile „unreadable … fail closed“ (M2), Zeile „a configuration that is invalid with it … the user file applies to everything else“ (N2). |

Gewichtet: 0.35·8.0 + 0.20·8.7 + 0.15·8.5 + 0.10·8.5 + 0.10·8.8 + 0.10·8.4 = 2.80 + 1.74 + 1.275 + 0.85 + 0.88 + 0.84 = **8.385 ≈ 8.4**

## Status der Befunde aus Versuch 2
| ID | Befund | Status | Beleg |
|---|---|---|---|
| M1 | Maschinendateien gelesen vor der Prüfung | **behoben**; neue Restrisiken siehe M2 und N3 | `load.rs:636-660` (erst `trust::verify_machine_file`, dann `read_file`); MSI-Komponente `MachineConfigFolder` in `packaging/wix/Tessera.wxs` mit `O:BAG:BAD:PAI(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;0x1200a9;;;BU)`. Tests: `untrusted_machine_paths_are_checked_before_they_are_read`, `review2_untrusted_policy_with_invalid_utf8_is_ignored`, `review2_untrusted_directory_named_like_a_machine_file_is_ignored`, `review2_untrusted_oversized_policy_is_ignored` |
| M2 | Laufzeitbefehle umgehen Sperren | **behoben** für alle WM-Befehle; Restlücken: Benutzerdatei (neu M1), FX-Anfragen (neu N9) | `policy.rs:44-144` (`match` ohne `_`), `policy.rs:294-314` (`every_command_is_classified` gegen `COMMANDS`), `policy.rs:320-351` (Doku-Tabelle generiert und geprüft), `LoadedConfig::runtime_locked_keys` (`load.rs:186-188`). Tests: `review2_runtime_commands_respect_locked_settings`, `review2_appended_policy_arrays_are_protected_at_runtime`, eigener `review3_lock_all_refuses_every_setting_command` |
| M3 | whkd-Namen sind FileDescriptions | **behoben** | `hotkey.rs:420-437` (`entry_for`: erst Exe, dann Beschreibung), `daemon/src/win/info.rs` (`file_description`, Übersetzungstabelle + 0409/04B0/04E4), `daemon/src/manager.rs:720-731`, Cache in `win/platform.rs`. Tests: `review2_whkd_app_names_match_the_file_description`, `applications_match_by_executable_or_file_description`, `application_bindings_match_the_file_description` (Daemon), eigener `review3_application_entries_precedence` |
| M4 | Defekte/neuere Policy → fail-open | **behoben** im Daemon und in der Bar; Restlücken: unlesbare Policy (neu M2), Hot-Reload (neu N1), FX-Dienst lädt weiterhin strikt mit `Config::default()` (neu N9) | `load.rs:871-940`, `load.rs:433-490` (unbekannte Schlüssel = Warnung), `daemon/src/manager.rs:108-116`, `bar/src/platform/mod.rs:141-143`. Tests: `review2_broken_policy_fails_closed`, `review2_policy_of_a_newer_version_still_applies`, `a_policy_with_invalid_values_locks_its_keys`, `an_unreadable_policy_locks_everything`, eigene `review3_fail_closed_property`, `review3_fallback_fuzz` |
| N1 | Per-App-Bindungen der Policy aushebelbar | **behoben** | `load.rs:539-549` (`merged_as_a_whole`), Sperrschlüssel ist die ganze Bindung. Tests: `hotkey_bindings_are_merged_as_a_whole`, `review2_user_cannot_override_a_policy_app_binding`, `review2_user_cannot_add_a_default_to_a_policy_binding` |
| N2 | Fehlende Maschinendateien nicht beobachtet | **behoben** | `load.rs:113-122` (`Sources::paths`), `load.rs:193-195` (`watch_paths`), `manager.rs:181`, `manager.rs:1001`. Test: `review2_missing_machine_files_are_watched` |
| N3 | Doppelte `apps`-Einträge | **behoben** | `validate.rs:243-256` (`app_entries`, auch leere Namen). Tests: `application_entries_naming_the_same_application`, `review2_duplicate_app_entries_are_reported` |
| N4 | `.pause_hook` falsch geparst | **behoben**; neues Detail N5 | `whkd.rs:306-334` (Direktive als Wort), `whkd.rs:256-289` (`Pause::bind`). Tests: `pause_hook_runs_with_the_pause_key`, `review2_whkd_pause_hook_is_a_directive` |
| N5 | `$wshell` geht verloren | **behoben** (approximiert und gemeldet) | `whkd.rs:69-121`. Tests: `wshell_shortcuts_define_the_object`, `review2_whkd_wshell_shortcuts_keep_working`, eigener `review3_whkd_wshell_command_line_is_one_script_argument` (das Skript bleibt ein Argument, Anführungszeichen bleiben erhalten) |
| N6 | Panic bei geschlossener Pipe | **behoben** | `cli/src/out.rs` (`outln!`/`out!`, `ERROR_NO_DATA` 232), `main.rs:1000-1003`. Tests: `review2_cli_ends_quietly_on_a_closed_pipe`, eigener `review3_cli_closed_pipe_and_typos` (`--help`, `commands`, `migrate --help`, `schema`: Exit 0, keine Panic) |
| N7 | `log -f` druckt fremde Logs | **behoben** | `cli/src/log.rs:48-130` (Präfix pro Programm, Offsets pro Datei, `--app`). Tests: `other_programs_logs_are_not_followed`, `a_file_seen_before_is_not_printed_again`, `review2_log_follow_stays_with_the_daemon_log` |
| N8 | `check --config <fehlt>` meldet „valid“ | **behoben** (auch `start`, `enable-autostart`) | `main.rs:378-388` (`explicit_config`). Tests: `explicit_configuration_files_must_exist`, `review2_check_with_a_missing_explicit_file_fails` |
| N9 | Tippfehler nur gegen WM-Befehle | **behoben** | `main.rs:325-360`. Tests: `subcommand_typos_suggest_subcommands`, `review2_subcommand_typos_suggest_subcommands`; manuell: `stat` → „did you mean 'start'?“ (Gleichstand mit `state`, Unterbefehl gewinnt wie dokumentiert) |
| N10 | Watcher übersieht verlinkte Konfiguration | **behoben** (Linux bestätigt, Windows nicht testbar) | `watch.rs:53-68` (`resolve`), `watch.rs:154-159`. Tests: `changes_of_a_linked_file_are_noticed`, `review2_watcher_notices_a_symlinked_config` |
| N11 | Flakiger Instanz-Test | **behoben** | `common/src/instance.rs:58-81` (privates Verzeichnis, Wartezeit nach Fork). 5 Läufe von `tessera-common` stabil |
| N12 | Doku-Fehler | **weitgehend behoben**; neue Ungenauigkeiten siehe M1, M2, N2, N9 | `configuration.md:13-18` (Watcher), Abschnitt „Application specific bindings“, `ipc.md` (kein `"data":null` mehr außer bei `lagged`), neue `docs/cli.md` mit Bless-Test (`reference.rs`). README sagt nicht mehr „neither … nor at runtime“, aber jetzt „cannot change in their file“ (siehe M1) |
| N13 | Restrisiken Windows-Sicherheit | **weitgehend behoben**; Rest N8, N10 | Erhöhter Betrieb: `exec` und Companions unelevated (`common/src/process.rs:163-406`, `daemon/src/win/platform.rs:586-613`), Bar führt Klick-`exec` selbst aus. Squatting: Ausweichname (`ipc/src/server.rs:381-433`, `client.rs:259-285`, `lib.rs:289-322`). Timeout-Race: `client.rs:145-155` + `settle_cancelled`. Tests: `a_squatted_pipe_name_is_recognized`, `private_names_extend_the_standard_name`, `an_operation_completed_before_its_cancellation_counts`, `command_lines_split_back_into_the_same_arguments` |

**Die drei absichtlich fehlschlagenden Tests aus Versuch 2.** Alle drei Entscheidungen halte ich für richtig:
- **`ahk_sample_migrates` (35 statt 34 Bindungen):** `!+_` wird zu `alt+shift+minus`. Das stimmt für US- und auch für deutsches Layout, und der Bericht nennt die Layout-Annahme (`ahk.rs:259-267`). Richtig.
- **`broken_policy_fails_open_at_startup`:** Ein Schlüssel einer neueren Version ist jetzt eine Warnung, die übrige Policy und die Benutzerdatei gelten. Für gemischte Versionen in Unternehmen ist das richtig. **Aber:** Das Entfernen ist nur bei Einstellungen harmlos. Innerhalb einer Regel (eines Array-Elements) ändert es deren Bedeutung (N4).
- **`missing_machine_files_are_not_watched`:** Der Daemon beobachtet jetzt `watch_paths()`, also alle drei Quellen. Richtig.

## Ausgeführte Prüfungen
- **Basis:** Worktree auf `1fc8107` (Merge „phase 2 review fixes (attempt 3)“). Diff gegen `188c129`: 44 Dateien, +4210/−474 Zeilen.
- **Bestehende Tests:**
  - `cargo test -p tessera-config -p tessera-ipc -p tessera-common -p tessera-cli` → **273 passed**. Davon cli 13+17+5, common 10, config 147+6+18+4+27, ipc 18+8; die Windows-Pipe-Tests sind unter Linux leer.
  - `cargo test -p tessera-daemon --lib` → 68 passed, 1 ignored (enthält `policy_tests.rs` und die Hotkey-Tests).
  - `tessera-common` 5× hintereinander → stabil.
- **Clippy:**
  - `cargo clippy --workspace --all-targets -- -D warnings` (Linux) → **Exit 0**.
  - `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings` → **Exit 0**.
- **Doku und Format:** `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps -p tessera-config -p tessera-ipc -p tessera-common -p tessera-cli` → Exit 0, ebenso mit `--target x86_64-pc-windows-gnu`. `cargo fmt --all --check` → sauber.
- **Property-Tests (Release):** `PROPTEST_CASES=3000` für die 6 Proptests von `tessera-config` → bestanden. Dazu meine `review3_fail_closed_property` und `review3_fallback_fuzz` mit je 5 000 Fällen → bestanden.
  - `review3_fail_closed_property` erzeugt zufällige Policies mit gültigen und ungültigen Werten. Geprüft wird: Keiner der von der Policy genannten Schlüssel nimmt je einen Benutzerwert an, jeder ist gesperrt, alle anderen behalten den Benutzerwert.
  - `review3_fallback_fuzz` setzt Policy und Benutzerdatei aus 22 Fragmenten zusammen (gültig, unbekannt, ungültig, kaputt, NUL, `[policy]`). Geprüft wird: keine Panic; der Fallback meldet genau dann einen Fehler, wenn das strikte Laden scheitert; ohne Fehler ist das Ergebnis identisch.
- **Eigene Tests:** `review-tests/phase-2-attempt-3.rs`, für den Lauf temporär als `[[test]]` an `tessera-cli` gehängt (Dev-Dependencies `tessera-daemon`, `toml`, `tokio`, `proptest`; danach zurückgesetzt). **23 Tests:**
  - 11 `review3_finding_*` schlagen erwartungsgemäß fehl.
  - 8 bestehen: Robustheit und Regression, darunter `review3_unknown_keys_are_removed_exactly` mit 13 Fundorten für unbekannte Schlüssel und 17 Kombinationen.
  - 4 sind ignoriert: 3 Hilfstests, die als Kindprozess laufen (unter `nobody` per `setpriv` bzw. mit `TESSERA_MACHINE_HOME`), und der Performance-Test.
- **Performance (Release, `review3_perf_unknown_keys_and_fallback`):** Policy 82 KiB mit 1 000 Regex-Regeln und 63 unbekannten Schlüsseln, Benutzerdatei mit 600 Regex-Regeln:
  - striktes Laden 463 ms (ohne die unbekannten Schlüssel 293 ms);
  - Fallback bei semantisch defekter Policy 1,08 s.
- **Manuelle CLI-Läufe** (Sandbox-Skript): `--help | head`, `commands | head`, `migrate --help | head` (Exit 0), `stat`, `fokus left` (Exit 2 mit Vorschlag), unbekannte Option (Exit 2), `check` ohne Datei, `migrate` mit defekter Policy (N7), `migrate` mit `.pause_hook komorebic toggle-pause` (N5).
- **Quellenvergleich:** whkd (`src/main.rs`, `parser/src/lib.rs`, README) und `src/hook.rs` von win-hotkeys, per raw.githubusercontent.com gelesen. Ergebnisse:
  - Getroffene Hotkeys werden immer blockiert; `Ignore` führt nur nichts aus.
  - Der Pause-Hook läuft bei jedem Druck der Pause-Taste.
  - `$wshell` wird nur für pwsh/powershell definiert.
  - `Default`/`Ignore` sind case-sensitiv.
- **Schwerpunktanalyse (Code gelesen, Windows-Teile nur gelesen):**
  - **Fail-closed – was wird gesperrt?**
    - Gültige Policy: ihre Blattschlüssel; zur Laufzeit zusätzlich die `append`-Arrays.
    - Ungültige Werte oder ungültiges Ergebnis: die Schlüssel, die sie setzt. Sie werden auf den Wert unterhalb der Benutzerdatei gesperrt, die Benutzerwerte dafür entfernt (`load.rs:753-765`).
    - Syntax oder Lesefehler: `"*"`, Benutzerdatei weggelassen.
    - Ein Policy-Array mit `append`, das selbst kaputt ist, sperrt das ganze Array auf den Default. Damit gelten weder die Benutzerregeln noch die Pflichtregeln. Das ist konsequent fail-closed, aber hart.
  - **Fail-closed – kann man ausbrechen?** Ja: über Workspace-Werte in der Datei (M1), über unlesbare Policies (M2), zur Laufzeit mit einer neu verteilten defekten Policy (N1), über FX-Anfragen (N9) und vermutlich über eine editierte Session-Datei. Diese legt zusätzliche Workspaces an (`core/src/wm/session.rs:140-142`), und `workspace_values_locked` (`manager.rs:912-916`) prüft `general.default_workspaces` nicht.
  - **Fail-closed – Aussperren aus einer brauchbaren Konfiguration?**
    - Ja, bei `"*"` (dokumentiert). Da die eingebauten Defaults **keine** Hotkeys enthalten (`HotkeySettings::default`), hat der Benutzer dann keine einzige Tastenkombination mehr. Empfehlung an Admins: Hotkeys in `defaults.toml`.
    - Bei einem Konflikt zwischen Policy und Benutzerdatei geht die ganze Benutzerdatei verloren (N2).
  - **Vertrauensprüfung:**
    - Die ACL-Auswertung ist korrekt: Allow-Typen 0/5/9/B, inherit-only ignoriert, `FILE_EXECUTE` gegen `FILE_DELETE_CHILD` sauber getrennt.
    - Fehler beim *Lesen* der Rechte werden aber als „ungeschützt“ gewertet (M2).
    - Prüfung und Lesen öffnen den Pfad getrennt (N3). `GetNamedSecurityInfoW` folgt Reparse-Points, eine vom Benutzer angelegte Junction wird also nicht erkannt.
  - **Befehlsklassifikation:**
    - Alle 103 Varianten sind geprüft, die Einordnung ist für den WM korrekt.
    - `manage`/`toggle-float` auf einzelne Fenster bleiben auch gegen Policy-`ignore`-Regeln erlaubt. Das ist dokumentiert und eine vertretbare Designentscheidung.
    - „Every command“ umfasst die FX-Anfragen nicht (N9).
  - **Hotkey-Matching:**
    - Die Exe gewinnt vor der Beschreibung; Groß-/Kleinschreibung (auch Unicode) spielt keine Rolle, `.exe` ist optional, Duplikate sind Fehler.
    - Die Mehrdeutigkeit gemeinsamer Beschreibungen („Java(TM) Platform SE binary“, Electron-Apps) ist dieselbe wie bei whkd. Kein Befund.
  - **whkd:**
    - `Ignore` wird zu `"pass"`. whkd schluckte die Tasten (win-hotkeys blockiert jeden getroffenen Hotkey). Die Abweichung wird gemeldet, und `[]` als treue Alternative ist dokumentiert. Als bewusste Designentscheidung vertretbar, außer bei `Default` (N6).
    - Ein Pause-Hook mit `toggle-pause` hebt sich auf (N5).
  - **CLI:** geschlossene Pipe, `log --app` und Tippfehler sind korrekt umgesetzt; Befund N7.
  - **Watcher:**
    - Verlinkte Dateien und Verzeichnisse funktionieren.
    - Ein Verzeichnis, das sich nicht beobachten lässt, schaltet *alle* Beobachtungen ab (`watch.rs:96-98`, Teil von M2).
    - Das zusätzliche Watcher-Objekt nach einer Änderung beobachtet die Startverzeichnisse doppelt. Das ist harmlos, weil entprellt wird.
  - **IPC-Ausweichname:**
    - Der Name hat 128 Bit aus `BCryptGenRandom`. Die Datei liegt im Benutzerprofil (nur Benutzer, SYSTEM und Admins), ihr Format wird geprüft.
    - Pipe-Namen sind für alle Benutzer auflistbar. Ein Fremder kann aber keine Instanz eines bestehenden Namens anlegen, denn `FILE_CREATE_PIPE_INSTANCE` hat nur der Benutzer. Außerdem prüfen Clients die Server-Identität.
    - Damit ist der Name nicht kaperbar; zwischen Absturz und Neustart bleibt nur ein DoS-Fenster. Lücke N8.
  - **Unelevated Start über explorer:**
    - Ohne explorer: Fehler. `exec` meldet ihn als Benachrichtigung (`manager.rs:594-598`), Companions bleiben im Backoff und starten, sobald die Shell da ist.
    - Mehrere Sitzungen: `GetShellWindow` gilt pro Desktop, also für die richtige Sitzung.
    - Explorer eines anderen Benutzers (Over-the-shoulder-Elevation): N10.
  - **WiX-SDDL:** Owner BA; geschützte, auto-vererbte DACL mit BA:FA, SY:FA (OICI) und BU:0x1200a9 (Lesen, Ausführen/Traversieren, Attribute; **kein** `FILE_DELETE_CHILD`, kein Schreiben). Das passt zu `check_acl` und zur Doku. `InstallerVersion="500"` ist für `MsiLockPermissionsEx` nötig und gesetzt. Dateien, die ein Angreifer vor der Installation angelegt hat, behalten ihren Owner und werden von der Owner-Prüfung abgelehnt (nur DoS).
- **Aufräumen:** `crates/cli/Cargo.toml` und `Cargo.lock` sind zurückgesetzt, Produktcode ist unverändert. Neu sind nur `review-tests/phase-2-attempt-3.rs` und dieser Bericht. Das Target-Verzeichnis `/tmp/review-p2v3-target` ist gelöscht.

## Stärken
- **Fail-closed sauber modelliert:** `PolicyUse` (`None`/`Apply`/`LockNamed`/`LockAll`) mit einer geordneten Kandidatenliste, Meldungstexte, die sagen, was weggelassen wurde, und die Benutzerdatei bleibt erhalten, wo es geht. Die Eigenschaft „kein Benutzerwert für einen Policy-Schlüssel“ hielt 5 000 Zufallsfällen stand.
- **Vorwärtskompatibilität mit exakter Lokalisierung:** Unbekannte Schlüssel werden über Span **und** Name gefunden. Das gilt auch für Inline-Tabellen in Arrays, Punkt-Schlüssel, Modi und den handgeschriebenen Binding-Deserializer. Mein Test mit 13 Fundorten und Kombinationen bestätigt die exakte Entfernung. Dazu kommt eine Obergrenze von 64.
- **Erschöpfende, generierte Sperrtabelle:** Compiler, Test gegen `COMMANDS` und Doku-Bless-Test sorgen dafür, dass kein neuer Befehl unklassifiziert durchrutscht.
- **Hotkeys für whkd-Umsteiger:** Das FileDescription-Matching liest die Übersetzungstabelle mit Fallbacks und cacht pro Pfad; die Präzedenz ist klar dokumentiert.
- **CLI:** robuste Ausgabe ohne Panic, Exit-Codes konsistent, generierte Referenz `docs/cli.md`.
- **Windows-Sicherheit durchdacht:** unelevated Start ohne Fallback auf erhöhte Rechte, Ausweichname mit kryptografischem Zufall, MSI-ACL korrekt.
- **Lints:** clippy, rustdoc und fmt sind auf beiden Targets ohne Befund.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel

**M1 – Werte pro Workspace in der Benutzerdatei umgehen gesperrte globale Werte**
- Fundstelle:
  - `crates/config/src/load.rs:739-832` (`assemble`: keine Prüfung gegen gesperrte Defaults);
  - Wirkung in `crates/core/src/model.rs:277` (`layout.unwrap_or(default)`) und `crates/core/src/wm/mod.rs:676` (`container_padding.unwrap_or(...)`);
  - Laufzeit-Semantik in `crates/config/src/policy.rs:11-16` und `36-39`.
- **BESTÄTIGT:** `review3_finding_workspace_values_in_the_user_file_bypass_global_locks`, `review3_finding_monitors_in_the_user_file_bypass_locked_default_workspaces`.
- Szenario 1: Die Policy setzt `[layout] default = "columns"`, `container_padding = 0`, `workspace_padding = 0`. Die Benutzerdatei setzt `[[monitors.workspaces]] name = "1", layout = "rows", container_padding = 40, workspace_padding = 33`.
  - Das Laden gelingt ohne Fehler und ohne Warnung.
  - Im Daemon läuft Workspace 1 mit `Rows` und den Benutzerwerten.
  - Gleichzeitig lehnt der Daemon `container-padding 0 0 40` und `workspace-layout 0 0 rows` ab, weil `policy.rs` genau diese Workspace-Werte den gesperrten globalen Schlüsseln zurechnet.
- Szenario 2: `general.default_workspaces = ["corp-1", "corp-2"]` gesperrt. Ein `[[monitors]] workspaces = [{ name = "mine" }]` des Benutzers ersetzt die Workspaces, während `new-workspace` und `workspace-name` abgelehnt werden.
- Warum mittel: Der Watcher wendet die Dateiänderung sofort an, die Laufzeitsperre bewirkt hier also nichts. Ein Admin kann Paddings und Layouts nur erzwingen, wenn er die gesamte `[[monitors]]`-Struktur aller Benutzer vorgibt. Das README verspricht „a policy whose settings users cannot change in their file“, `tesserac check` warnt nicht. Das ist dieselbe Klasse wie M2 aus Versuch 2, nur über die Datei.
- Fix:
  - In `assemble` nach dem Merge Workspace-Werte entfernen, deren globaler Default gesperrt ist (`layout`, `layout_rules` bei `layout.default`; Paddings), mit Warnung.
  - Bei gesperrtem `general.default_workspaces` die Workspace-Liste aus `[[monitors]]` der Benutzerdatei ignorieren.
  - Alternativ die Laufzeitsperre auf genau dieselben Schlüssel beschränken und das dokumentieren. Dann muss aber das README angepasst werden, und Admins brauchen einen Weg, Workspace-Werte zu sperren.
  - Ebenso `workspace_values_locked` auf `general.default_workspaces` erweitern (Session-Wiederherstellung).

**M2 – Eine geschützte, für Benutzer unlesbare Policy wird ignoriert (fail-open)**
- Fundstelle:
  - `crates/config/src/trust.rs:176-178` (Windows: `GetNamedSecurityInfoW` braucht `READ_CONTROL`);
  - `trust.rs:219` (Unix: `stat` braucht Suchrecht auf dem Verzeichnis);
  - `crates/config/src/load.rs:646-657`: **jeder** Fehler der Prüfung führt zu „ignored because …“ → `PolicyState::Absent`.
- **BESTÄTIGT** unter Linux als exaktes Analogon (`review3_finding_unreadable_protected_policy_fails_open`): Verzeichnis root-eigen mit Modus 0700, `policy.toml` 0600, Laden als `nobody`. Ergebnis: `error: None`, keine Sperren, der Benutzerwert gilt; die Warnung lautet „ignored because cannot read its permissions“.
- Windows **VERMUTET** (gleicher Codepfad): Ein Admin, der die Policy „verstecken“ will (`icacls … /inheritance:r /grant:r Administrators:F SYSTEM:F`, ohne Users), nimmt Benutzern `READ_CONTROL`. Die Policy gilt dann für keinen Standardbenutzer, und auch nicht für Admins ohne Elevation (die Administrators-SID ist im gefilterten Token deny-only). Der Admin selbst sieht beim Test mit erhöhtem `tesserac check` die Policy als angewendet.
- `configuration.md:84` verspricht für „`policy.toml` is protected but cannot be applied: **unreadable**, …“ ausdrücklich **fail closed**.
- Folgeeffekt (**BESTÄTIGT**, `review3_finding_unreadable_machine_directory_disables_hot_reload_of_the_user_file`): Lässt sich das Maschinenverzeichnis nicht beobachten, scheitert `watch_files` als Ganzes (`watch.rs:96-98`, `?`). Der Daemon schaltet dann den Hot-Reload **auch der Benutzerdatei** ab (`manager.rs:1026`).
- Fix:
  - „Rechte nicht lesbar“ von „ungeschützt“ unterscheiden. Ist das *Verzeichnis* geschützt und existiert die Datei, ist sie von einem Admin angelegt; dann fail-closed (`LockAll`) statt ignorieren.
  - Unter Windows die Datei mit `READ_CONTROL` öffnen und `GetSecurityInfo` am Handle verwenden. Das hilft auch gegen N3.
  - Watcher-Fehler pro Verzeichnis tolerieren (wie in `watch_extra`).

### Niedrig

**N1 – Hot-Reload lädt strikt: eine zur Laufzeit verteilte, nicht anwendbare Policy wird bis zum Neustart nicht durchgesetzt**
- Fundstelle: `crates/daemon/src/manager.rs:979-985` (`reload` nutzt `tessera_config::load`), `527-531`. **BESTÄTIGT** (`review3_finding_hot_reload_does_not_fail_closed`).
- Szenario: Der Benutzer ist angemeldet, ohne Policy. Der Admin verteilt eine Policy mit Tippfehler.
  - Der Reload scheitert, der laufende Zustand ohne Sperren bleibt.
  - `focus-follows-mouse enable` gelingt weiterhin, ein Neustart würde den Schlüssel sperren.
- Dokumentiert ist das als „the running configuration (and its locks) stays active“. Es widerspricht aber dem Geist von M4 aus Versuch 2: Bis zur nächsten Anmeldung gilt fail-open.
- Fix: Auch der Reload nutzt `load_with_fallback`, wenn sich eine Maschinendatei geändert hat (oder grundsätzlich), und meldet den Fehler.

**N2 – Konflikt zwischen Policy und Benutzerdatei: beim Start geht die ganze Benutzerdatei verloren**
- Fundstelle: `crates/config/src/load.rs:899-925` (Kandidat „Policy anwenden, Benutzerdatei weglassen“ kommt vor `LockNamed`). **BESTÄTIGT** (`review3_finding_a_conflicting_policy_drops_the_whole_user_file`).
- Szenario: Die Policy bindet `alt+r`. Der Benutzer betritt seinen Resize-Modus mit `alt+r`, wie in der Standardvorlage. Jede Datei ist für sich gültig, zusammen nicht („same key combination as the global binding“).
  - Beim Start werden **alle** Benutzereinstellungen verworfen (`resize_delta` 42 → 50, alle Hotkeys, Regeln, Bar).
  - Beim Hot-Reload wird dagegen die Policy nicht angewendet (N1).
- `configuration.md:84` beschreibt für „a configuration that is invalid with it“, dass „the user file applies to everything else“. Die Doku ist mehrdeutig, und das Verhalten ist unverhältnismäßig.
- Fix: Bei einem Konflikt nur die kollidierenden Benutzereinträge entfernen (z. B. den Modus, mit Warnung). Die Doku-Tabelle präzisieren.

**N3 – TOCTOU zwischen Vertrauensprüfung und Lesen der Maschinendateien**
- Fundstelle: `crates/config/src/load.rs:641-659`. `trust::verify_machine_file` (Pfad) und `read_file` (Pfad) öffnen getrennt, Reparse-Points werden gefolgt.
- **BESTÄTIGT** unter Linux (`review3_finding_machine_file_is_read_from_another_place_than_checked`): Ein Verzeichnis-Link wird zwischen einem geschützten und einem weltbeschreibbaren Verzeichnis umgeschaltet. Die Datei des weltbeschreibbaren Verzeichnisses wird nach 16–382 Ladevorgängen als geschützte Policy angewendet.
- Windows **VERMUTET**: Das braucht eine vom Benutzer angelegte Junction `C:\ProgramData\Tessera`, möglich nur ohne MSI (portable Installation), und eine geschützte Datei gleichen Namens als Köder. Danach kann eine benutzerübergreifende Policy mit `exec`-Hotkeys eingeschleust werden. Wegen der Vorbedingungen niedrig.
- Fix: Datei einmal öffnen; Sicherheitsdeskriptor, Größe und Inhalt am **Handle** prüfen bzw. lesen; Reparse-Points im Pfad ablehnen (`FILE_FLAG_OPEN_REPARSE_POINT`, `GetFinalPathNameByHandleW`).

**N4 – Ein unbekannter Schlüssel in einer Policy-Regel wird entfernt und erweitert die Regel**
- Fundstelle: `crates/config/src/load.rs:433-466`. **BESTÄTIGT** (`review3_finding_unknown_condition_in_a_policy_rule_widens_the_rule`).
- Szenario: Eine Policy einer neueren Version setzt `[[rules]] exe = "chrome.exe", title_v2 = {…}, action = "ignore"`. Diese Version entfernt `title_v2` mit Warnung, und die Regel ignoriert nun **jedes** Chrome-Fenster. Dasselbe gilt für künftige Schlüssel wie `enabled = false` in Regeln oder Bindungen.
- Fix: Unbekannte Schlüssel in Array-Elementen (`rules`, `monitors`, Bar-Overrides) und Bindungen nicht entfernen, sondern das ganze Element verwerfen bzw. fail-closed sperren. Mit Warnung.

**N5 – whkd: `.pause_hook komorebic toggle-pause` hebt die Pause-Taste auf**
- Fundstelle: `crates/config/src/migrate/whkd.rs:270-288`. **BESTÄTIGT** (`review3_finding_whkd_pause_hook_with_toggle_pause_cancels_out`; manuell: `"alt+shift+p" = ["toggle-pause", "toggle-pause"]`).
- Szenario: Mit dem naheliegenden Hook pausiert ein komorebi-Nutzer WM und whkd gemeinsam. Nach der Migration pausiert und entpausiert dieselbe Taste in einem Druck. Der Bericht nennt das „approximated … as in whkd“.
- Fix: Einen Hook, der selbst `toggle-pause` ist, nicht anhängen (bzw. melden).

**N6 – whkd: `Default : Ignore` ändert das Verhalten ohne Berichtseintrag**
- Fundstelle: `crates/config/src/migrate/whkd.rs:193-205` (Meldung nur für Nicht-Default), `222-229`. **BESTÄTIGT** (`review3_finding_whkd_default_ignore_is_not_reported`).
- In whkd schluckte `Default : Ignore` die Tasten in allen übrigen Anwendungen. Tessera reicht sie weiter, und der Bericht nennt nur „migrated: default: pass“.
- Fix: wie für `<App> : Ignore` als „approximated“ melden (oder `[]` erzeugen).

**N7 – `tesserac migrate` verweigert eine gültige Migration wegen einer defekten Policy und gibt der Migration die Schuld**
- Fundstelle: `crates/cli/src/main.rs:677-690`, `718-720`. **BESTÄTIGT** (`review3_finding_migrate_refuses_a_valid_migration_because_of_a_broken_policy`).
- Mit einer defekten `policy.toml` meldet `migrate` „the migrated configuration is invalid and was not written“. Die Migration selbst ist gültig. Ohne `--force` kann der Benutzer nicht migrieren, bis der Admin die Policy repariert.
- Fix: Fehler der Maschinendateien getrennt ausweisen, die Migration selbst gegen die eingebauten Defaults validieren und schreiben, die Policy-Folgen als Warnung nennen.

**N8 – IPC: Clients probieren den Ausweichnamen nicht, wenn der Besetzer den Standardnamen dauerhaft „busy“ hält**
- Fundstelle: `crates/ipc/src/client.rs:242-268` (`PIPE_BUSY` bis zur Frist → `Timeout`; `standard_name_unusable(Timeout) == false`), dagegen `crates/ipc/src/server.rs:347-356` (Busy gilt als Squatting).
- **VERMUTET** (nur Windows). Die Asymmetrie belegen die bestehenden Unit-Tests `private_names_are_tried_when_the_standard_name_is_unusable` und `a_squatted_pipe_name_is_recognized` selbst.
- Szenario: Ein anderer Benutzer legt den Namen mit einer Instanz an und verbindet sich selbst damit. Der Daemon weicht korrekt auf den privaten Namen aus, aber `tesserac`, Bar und Settings warten 5 s auf den Standardnamen und geben dann „timed out“ zurück. Damit ist der DoS, den der Fix verhindern soll, wieder da.
- Daneben, vermutet: `verify_server` (`security.rs:177-196`) prüft nur die Benutzer-SID, nicht die Integritätsstufe. Ein Low-IL-Prozess desselben Benutzers würde als Server akzeptiert.
- Fix: Nach Ablauf eines Teils der Frist bei `PIPE_BUSY` den veröffentlichten Namen probieren. Mindest-Integrität „medium“ beim Server verlangen.

**N9 – Der FX-Dienst liegt außerhalb des Policy-Mechanismus**
- Fundstelle:
  - `crates/fx/src/service.rs:222` (`Service::new(&Config, …)`, keine Sperrschlüssel) und `796-…` (`SetWallpaper`, `SetEffect`, `SetPaused` ohne Prüfung);
  - `crates/fx/src/win/mod.rs:140-150` und `control.rs:63-75` (striktes `tessera_config::load`, Fallback `Config::default()`).
- **VERMUTET** (Codelesen; `grep -rn "locked_setting_for\|runtime_locked_keys" crates/fx` liefert nichts).
- Szenario: Eine Policy sperrt `wallpaper.default` oder `rgb.effect`. `tesserac fx wallpaper <x>` bzw. ein Bar-Klick ändert sie trotzdem.
- Bei defekter Policy verwirft FX die Benutzereinstellungen ganz. Das ist das alte M4-Verhalten, harmlos nur, weil FX per Default aus ist.
- Das README sagt „runtime commands … are refused (every command is classified)“.
- Fix: FX lädt mit `load_with_fallback` und prüft seine Anfragen gegen die Sperrschlüssel (Zuordnung Anfrage → Schlüssel wie in `policy.rs`).

**N10 – Unelevated Start: Der Shell-Prozess wird nicht geprüft**
- Fundstelle: `crates/common/src/process.rs:308-322` (`GetShellWindow` → `OpenProcess(PROCESS_CREATE_PROCESS)`, ohne Prüfung von Benutzer-SID und Elevation des Shell-Tokens). **VERMUTET** (Codelesen, nur Windows; kein Test dieses Pfads).
- Szenario Over-the-shoulder-Elevation: Ein Standardbenutzer startet `tessera.exe` mit den Anmeldedaten eines Admins.
  - Die Bar und `exec` laufen dann als der *Desktop*-Benutzer statt als der Daemon-Benutzer.
  - Die Bar sucht die Pipe mit der eigenen SID und erreicht den Daemon nie.
- Ein erhöhter explorer (selten) würde Kinder erhöht starten.
- Fix: Das Token der Shell prüfen (gleiche Benutzer-SID wie der Daemon, nicht erhöht), sonst mit klarer Meldung ablehnen. Den Pfad in der Windows-CI testen.

## Was für eine höhere Note nötig wäre
1. **M1 und M2 beheben:**
   - Workspace-Werte unter gesperrten globalen Defaults in der Datei entfernen oder sperren (oder die Laufzeitsperre und das README darauf abstimmen) und die Session-Wiederherstellung für `default_workspaces` einbeziehen.
   - Nicht lesbare Rechte einer Datei in einem geschützten Verzeichnis fail-closed behandeln.
   - Der Watcher darf an einem Verzeichnis nicht komplett scheitern.
2. **Policy-Pfade vereinheitlichen:**
   - Hot-Reload mit Fallback (N1).
   - Konflikte nur teilweise auflösen (N2).
   - Prüfen und Lesen am selben Handle (N3).
   - Unbekannte Schlüssel in Array-Elementen nicht stillschweigend entfernen (N4).
   - FX einbeziehen (N9).
3. **Migration:** `toggle-pause`-Hook (N5), `Default : Ignore` melden (N6), Policy-Fehler bei `migrate` getrennt ausweisen (N7).
4. **Windows:** Client-Ausweichname bei dauerhaftem `PIPE_BUSY` (N8) und Prüfung des Shell-Tokens (N10). Integrationstests in der Windows-CI für Squatting, unelevated Start und eine echte ACL-Prüfung (`trust::verify_machine_file` auf einer Datei mit gesetzter DACL).
5. **Doku:** README-Aussagen zu Datei und „every command“ präzisieren; die Fallback-Tabelle für unlesbare und konfliktierende Policies korrigieren; Admins raten, Hotkeys in `defaults.toml` zu liefern (sonst hat der Benutzer bei `"*"` keine).

## Begründung der Note
Die Arbeit zwischen Versuch 2 und 3 ist erneut stark. Alle 4 mittleren und alle 13 niedrigen Befunde sind behoben, jeweils mit Regressionstests. Die neuen Mechanismen sind sorgfältig gebaut, und meine Property- und Fuzz-Tests mit je 5 000 Fällen fanden in der Fail-closed-Kernlogik und im Entfernen unbekannter Schlüssel keinen Fehler:
- Fail-closed-Fallback mit geordneten Kandidaten;
- präzise Entfernung unbekannter Schlüssel;
- erschöpfende, generierte Befehlsklassifikation;
- FileDescription-Matching;
- Ausweichname der Pipe;
- unelevated Start.

clippy, rustdoc und fmt sind auf beiden Plattformen sauber, die Testzahl stieg von 196 auf 273, und eine generierte CLI-Referenz schließt die letzte Doku-Lücke. Deshalb steigt die Note von 8.0 auf 8.4.

Zu 8.5 reicht es nicht. Die Schwelle verlangt „keine bekannten Kritisch/Hoch/Mittel-Bugs“, und ich habe zwei mittlere Befunde mit fehlschlagenden Tests belegt. Beide treffen das Enterprise-Versprechen der Policy:
- Ein Benutzer kann gesperrte Layout-, Padding- und Workspace-Vorgaben über Workspace-Werte in seiner Datei ohne jede Warnung aushebeln (M1). Die Laufzeitsperre derselben Werte läuft dadurch ins Leere.
- Eine Policy, die der Admin nur für Admins lesbar macht, wird für Benutzer stillschweigend ignoriert (M2), obwohl die Doku genau für „unreadable“ fail-closed zusagt.

Dazu kommen zehn niedrige Befunde, vier davon an den Rändern der Policy (Hot-Reload, Konflikte, TOCTOU, Regel-Erweiterung). Rechnerisch ergibt sich **8.385 ≈ 8.4**, und die Schwellenregel schließt ein Bestehen unabhängig davon aus.

Niedriger als 8.4 ist nicht gerechtfertigt:
- Es gibt keinen kritischen oder hohen Befund.
- M2 setzt eine bewusste, wenn auch plausible Fehlkonfiguration durch den Admin voraus.
- M1 betrifft nur Workspace-Werte, nicht Hotkeys, Regeln oder `general.*`.
- Die niedrigen Befunde sind lokal und mit überschaubaren Änderungen behebbar.
- Laden, Validieren, Migrieren, IPC und CLI sind robust und gut getestet.
- Die Windows-Pfade, die hier nicht laufen, sind sorgfältig geschrieben und clippy-sauber.

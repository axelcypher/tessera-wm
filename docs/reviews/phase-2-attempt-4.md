# Review Phase 2 – Konfiguration, IPC, Common, CLI (Versuch 4)
**Note: 8.7 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Versuch 4 behebt alle 12 Befunde aus Versuch 3 (M1, M2, N1–N10). Die Fixes stecken in drei Commits (`332b14e`, `e30cfcb`, `09f7f23`, zusammen etwa +2 380/−220 Zeilen). Die Tests des Reviewers aus Versuch 3 sind als Regressionssuiten übernommen (`crates/config/tests/review_p2v3.rs`, `crates/cli/tests/review_p2v3.rs`, `crates/daemon/src/manager/policy_tests.rs`). Die vier Crates haben jetzt 348 Tests (Versuch 3: 273; davon 23 aus den Phase-4-Reviews). Die wichtigsten Änderungen:
- **Sperren pro Workspace (M1):** `strip_workspace_overrides` (`crates/config/src/load.rs:894-932`) entfernt Workspace-Werte unter gesperrten globalen Schlüsseln, mit Warnung. Die Session-Wiederherstellung respektiert jetzt auch `general.default_workspaces`.
- **Fail-closed für unlesbare Dateien (M2):** `trust::open_machine_file` (`crates/config/src/trust.rs:171-215`) unterscheidet zwischen „ungeschützt“ (ignorieren) und „im geschützten Verzeichnis, aber nicht lesbar“ (alles sperren). Geprüft wird am Handle, aus dem danach gelesen wird (N3).
- **Hot-Reload:** Daemon und FX wenden den Fallback an, wenn die Policy mehr sperrt als die laufende Konfiguration (`LoadedConfig::locks_beyond`, N1).
- **Konflikte zwischen Policy und Benutzerdatei:** Nur die kollidierenden Einträge fallen weg (`without_conflicts`, N2).
- **Unbekannte Schlüssel:** In einer Regel lassen sie die Regel weg, in einem Listenelement oder einer Bindung den ganzen Wert, der dann gesperrt bleibt (N4).
- **FX-Dienst:** Er lädt mit Fallback und lehnt Anfragen ab, die gesperrte Einstellungen ändern (N9).
- **IPC und Prozessstart:**
  - Clients probieren den Ausweichnamen, wenn der Standardname „busy“ bleibt (N8).
  - Server unter mittlerer Integrität werden abgelehnt.
  - Das Token der Shell wird vor dem unelevated Start geprüft (N10).
- **Migration:** Pause-Hook, `Default : Ignore` und die Schuldzuweisung bei `migrate` sind korrigiert (N5–N7).

clippy (Linux und Windows-gnu, alle Targets), rustdoc und fmt sind ohne Befund. Meine Property-Tests finden keinen Fehler: Workspace-Sperren und Konfliktauflösung je 1 000 Fälle.

Ich habe **keinen kritischen, hohen oder mittleren Befund** gefunden. Es bleiben 4 niedrige Befunde, davon 2 mit fehlschlagendem Test bestätigt:
- **V4-N1:** Eine Policy mit `append = ["monitors"]` schaltet die Workspace-Sperre aus.
- **V4-N2:** Ein Maschinenverzeichnis, dessen Rechte Benutzer nicht lesen dürfen, wird ignoriert (fail-open). Das ist dokumentiert, aber das README verspricht mehr.
- **V4-N3 (vermutet):** Der Fallback der Server-Prüfung akzeptiert einen Sandbox-Prozess desselben Benutzers.
- **V4-N4 (eingeräumt):** Die Bar lädt beim Hot-Reload weiter strikt.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.6 | Alle 12 Befunde aus Versuch 3 sind behoben und durch Regressionstests abgesichert. Die Kernlogik hält meinen Property-Tests stand: Workspace-Sperren über Policy, Maschinendefaults und Benutzerdatei, gültige und defekte Policy, je 1 000 Fälle. Ebenso die Konfliktauflösung: Die Policy wird nie geschwächt, unbeteiligte Benutzerwerte bleiben erhalten. Auch die „nobody“-Tests für unlesbare Policies bestehen. Abzug für 2 bestätigte Restlücken an den Rändern von M1 und M2 (V4-N1, V4-N2), eine vermutete IPC-Lücke (V4-N3) und die eingeräumten Lücken (Bar-Reload, zwei N1-Randfälle bei defekter Benutzerdatei). |
| Feature-Vollständigkeit | 20 % | 8.9 | Neu: FX unter der Policy, teilweise Übernahme konfliktbehafteter Benutzerdateien, Hot-Reload mit Fail-closed, Prüfung am Handle, Integritätsprüfung des Servers, Prüfung des Shell-Tokens, Migrationsdetails. Es fehlen weiter Base16-Themes (nur gemeldet) und Fail-closed beim Reload der Bar (V4-N4). |
| Testqualität & Abdeckung | 15 % | 8.7 | 348 Tests in den vier Crates (+75), dazu 5 Policy-Tests im Daemon und 2 FX-Tests. Gut: Die Tests des Reviewers sind als Suiten übernommen, darunter die echten Rechte-Tests als `nobody` per `setpriv`. Lücken: Die Windows-Pfade (`GetSecurityInfo` am Handle, `GetFinalPathNameByHandleW`, Shell-Token, Integrität, Ausweichname bei `PIPE_BUSY`) sind nur als reine Funktionen getestet oder gar nicht. Es gibt keinen Test für `append = ["monitors"]`. |
| Performance / geringe Last | 10 % | 8.6 | Der neue Code kostet nur im Fehlerfall: 300 Regex-Regeln plus Konflikt laden in 24 ms statt 14 ms (Debug). Die Prüfung am Handle spart ein zweites Öffnen. Der FX-Dienst lädt mit Fallback, so oft wie bisher. |
| Codequalität | 10 % | 8.8 | clippy `-D warnings` ist auf Linux und Windows (gnu, alle Targets) sauber, ebenso rustdoc `-D warnings` und `fmt`. Klare Typen (`Refusal`, `UnknownScope`, `PolicyUse`), erschöpfendes `match` auch für FX-Anfragen, SAFETY-Kommentare im neuen unsafe-Code. Abzug: Der pauschale Frühausstieg in `strip_workspace_overrides` verursacht V4-N1. Der Vergleich `real_dir != dir` ist unter Windows wegen des `\\?\`-Präfixes immer wahr (harmlos, nur eine doppelte Prüfung). Der Fallback in `verify_server` ist asymmetrisch (V4-N3). |
| Dokumentation | 10 % | 8.6 | Gründlich nachgezogen: Fallback-Tabelle, Workspace-Sperren, unbekannte Schlüssel in Einträgen, Rechte („Users must be able to read“), FX-Sperren, IPC-Ausweichname, Migration, Rat zu Hotkeys in `defaults.toml`. Ungenau: README „also one users may not read … fails closed“ (V4-N2); „A policy that sets `[[monitors]]` itself decides the workspaces' values“ gilt nicht mit `append` (V4-N1); `ipc.md` nennt den Owner-Fallback „for an elevated server“, der Code prüft das nicht (V4-N3); die Bar fehlt im Satz „follows the same rules“ (V4-N4). |

Gewichtet: 0.35·8.6 + 0.20·8.9 + 0.15·8.7 + 0.10·8.6 + 0.10·8.8 + 0.10·8.6 = 3.010 + 1.780 + 1.305 + 0.860 + 0.880 + 0.860 = **8.695 ≈ 8.7**

## Status der Befunde aus Versuch 3
| ID | Befund | Status | Beleg |
|---|---|---|---|
| M1 | Workspace-Werte umgehen gesperrte globale Werte | **behoben**; Restlücke mit `append = ["monitors"]` (neu V4-N1) | `load.rs:875-879` (`WORKSPACE_OVERRIDES`), `894-932` (`strip_workspace_overrides`), Aufrufe für Maschinendefaults und Benutzerdatei `load.rs:958`, `983`; Session: `daemon/src/manager.rs:347`, `983-995` (`NewWorkspace` ergänzt). Tests: `review3_workspace_values_in_the_user_file_respect_global_locks`, `review3_monitors_in_the_user_file_respect_locked_default_workspaces`, `review3_a_broken_policy_locks_workspace_values_too`, Daemon: `workspace_values_in_the_user_file_do_not_bypass_global_locks`, `locked_default_workspaces_are_kept_by_the_file_and_the_session`; eigener `review4_workspace_override_strip_property` (1 000 Fälle, auch mit defekter Policy und Werten in `defaults.toml`) |
| M2 | Unlesbare geschützte Policy wird ignoriert | **behoben** für Dateien und für nicht einsehbare Verzeichnisse mit lesbaren Rechten; ein Verzeichnis, dessen Rechte nicht lesbar sind, bleibt fail-open (dokumentiert, neu V4-N2). Watcher-Folgefehler behoben | `trust.rs:171-215` (`Refusal::Unreadable` nach geprüftem Verzeichnis), `load.rs:777-783` (Fehler statt Ignorieren → `LockAll`), `watch.rs:101` (Fehler pro Verzeichnis toleriert). Tests (als `nobody`): `review3_unreadable_protected_policy_fails_closed`, `review3_unreadable_machine_directory_keeps_hot_reload_of_the_user_file` |
| N1 | Hot-Reload ohne Fail-closed | **behoben** in Daemon und FX; Restlücken eingeräumt: Bar (neu V4-N4) und zwei Randfälle bei gleichzeitig defekter Benutzerdatei (die Benutzerdatei fällt ganz weg, oder ein bereits gesperrter Schlüssel behält bis zur Reparatur den alten Policy-Wert) | `load.rs:211-216` (`locks_beyond`), `manager.rs:1059-1078`, `fx/src/control.rs:174-195`. Tests: `review3_locks_beyond_the_running_configuration`, Daemon: `a_broken_policy_deployed_at_runtime_is_enforced_by_the_hot_reload`, FX: `a_policy_that_cannot_be_applied_is_enforced_at_reload` |
| N2 | Konflikt verwirft die ganze Benutzerdatei | **behoben**. Zeigt der Fehler auf den Teil der Policy, fällt grob die ganze Sektion weg (dokumentiert) | `load.rs:1100-1182` (`entries_at`, `without_conflicts`), Kandidatenreihenfolge in `load_from_with_fallback` (die Policy wird immer vor `LockNamed` ohne Benutzerdatei versucht). Tests: `review3_a_conflicting_policy_leaves_out_only_the_conflict`, `review3_a_conflict_in_the_policys_part_leaves_out_the_users_section`; eigene `review4_conflict_resolution_never_weakens_the_policy` (1 000 Fälle: kein Panic, Policy-Werte und -Bindungen gelten immer, unbeteiligte Benutzerwerte bleiben, Fallback-Fehler genau dann, wenn strikt scheitert) und `review4_conflict_with_the_policys_mode_drops_all_user_hotkeys` (hält das grobe Verhalten fest) |
| N3 | TOCTOU zwischen Prüfung und Lesen | **behoben** | `trust.rs:192-213`: Datei einmal öffnen, Owner und DACL am Handle prüfen (Windows `GetSecurityInfo`, Unix `fstat`), dann das tatsächliche Verzeichnis prüfen (`GetFinalPathNameByHandleW` bzw. `/proc/self/fd`); `load.rs:765` liest aus demselben Handle. Test: `review3_machine_file_is_read_from_the_place_it_was_checked` (Link-Umschaltung, Linux) |
| N4 | Unbekannter Schlüssel erweitert eine Regel | **behoben** | `load.rs:483-527`, `576-595` (`unknown_key_scope`). Tests: `review3_unknown_condition_in_a_policy_rule_does_not_widen_the_rule`, `review3_unknown_keys_in_bindings_and_lists_lock_the_value`, `review3_unknown_keys_in_machine_default_entries`; eigener `review4_unknown_keys_inside_entries` (zwei Regeln mit unbekanntem Schlüssel in einem `append`-Array, ein Monitor-Element, eine Modus-Bindung) |
| N5 | whkd: Pause-Hook `toggle-pause` hebt sich auf | **behoben** | `whkd.rs:282-293`. Test: `review3_whkd_pause_hook_with_toggle_pause_does_not_cancel_out` |
| N6 | whkd: `Default : Ignore` ohne Bericht | **behoben** | `whkd.rs:194-203`. Test: `review3_whkd_default_ignore_is_reported` |
| N7 | `migrate` gibt der Migration die Schuld | **behoben** | `cli/src/main.rs:667-696` (`validate_migration`: erst allein, dann mit Maschinendateien, Maschinenfehler als Warnung). Tests: `crates/cli/tests/review_p2v3.rs` (4) |
| N8 | Clients probieren den Ausweichnamen nicht bei dauerhaftem `PIPE_BUSY`; Integrität des Servers | **behoben**; Restlücke im Owner-Fallback (neu V4-N3, vermutet) | `ipc/src/client.rs:263-300` (500 ms, danach privater Name, sonst Warten bis zur Frist), `security.rs:189-205` (Integrität ≥ medium), `lib.rs` (`Integrity::may_serve`). Tests: `standard_name_unusable` (Unit), `sandboxed_processes_may_not_serve` |
| N9 | FX-Dienst außerhalb der Policy | **behoben** (Code gelesen, Tests von clippy kompiliert, nicht ausgeführt) | `fx/src/service.rs:213-226` (erschöpfendes `settings_changed_by`), `911` (Prüfung vor jeder Anfrage), `fx/src/control.rs:66` (`load_with_fallback`), `fx/src/win/mod.rs:143`. Tests: `requests_that_change_locked_settings_are_refused`, `a_policy_that_cannot_be_applied_is_enforced_at_reload` |
| N10 | Shell-Token beim unelevated Start nicht geprüft | **behoben** (nur Windows, ungetestet außer der reinen Entscheidung) | `common/src/process.rs:172-183` (`shell_may_start_programs`), `285-318` (`verify_shell`: `EqualSid` der Token-Benutzer, `TokenElevationTypeFull`), `404` (vor `PROC_THREAD_ATTRIBUTE_PARENT_PROCESS`). Test: `only_the_users_own_unelevated_shell_starts_programs` |

## Ausgeführte Prüfungen
- **Basis:** Worktree auf `d33fb88` (Merge der Wallpaper-Szenen in die Review-Fixes). Fix-Commits:
  - `332b14e`: 13 Dateien, +2004/−178;
  - `e30cfcb`: 5 Dateien, +169/−23;
  - `09f7f23`: 4 Dateien, +208/−18.
- **Bestehende Tests:**
  - `cargo test -p tessera-config -p tessera-ipc -p tessera-common -p tessera-cli` → **348 passed**, 0 failed. Davon cli 17+17+5+4, common 11, config 166+4+6+18+23+4+19+27, ipc 19+8. Die Windows-Pipe-Tests sind unter Linux leer.
  - Die 3 ignorierten Tests in `review_p2v3.rs` sind Hilfstests, die als Kindprozess (`nobody`) laufen. Sie wurden ausgeführt, denn der Worktree läuft als root mit `setpriv`.
  - `cargo test -p tessera-daemon --lib policy` → 5 passed, 1 ignored (Hilfstest).
- **Clippy:**
  - `cargo clippy --workspace --all-targets -- -D warnings` → **Exit 0**.
  - `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings` → **Exit 0**.
- **Doku und Format:** `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` für die vier Crates → Exit 0. `cargo fmt --all --check` → Produktcode sauber.
- **Eigene Tests:** `review-tests/phase-2-attempt-4.rs`, für den Lauf temporär als `[[test]]` an `tessera-config` gehängt (keine neuen Abhängigkeiten; danach zurückgesetzt). **8 Tests:**
  - 2 `review4_finding_*` schlagen erwartungsgemäß fehl (V4-N1, V4-N2).
  - 4 bestehen: die zwei Property-Tests (`REVIEW4_CASES=1000`), das grobe Konfliktverhalten und die unbekannten Schlüssel in Einträgen.
  - 2 sind ignoriert: ein Hilfstest für `nobody` und der Zeittest.
  - clippy `-D warnings` und fmt sind für die Datei sauber.
- **Zeitmessung (Debug, `review4_timing_conflict_resolution`):** Benutzerdatei mit 300 Regex-Regeln und einer Bindung, die mit dem Modus der Policy kollidiert. Striktes Laden 14 ms (Fehler), Fallback mit Konfliktauflösung 24 ms; alle 300 Regeln bleiben, nur `[hotkeys]` fällt weg.
- **Schwerpunktanalyse (Code gelesen, Windows-Teile nur gelesen):**
  - **Workspace-Sperren:**
    - `policy_locks` sammelt die Blattschlüssel der Policy, die zurückgehaltenen Werte (`withheld`) und die `append`-Arrays.
    - `strip_workspace_overrides` wird auf Maschinendefaults und Benutzerdatei angewendet, im strikten Laden wie im Fallback, also auch beim Hot-Reload.
    - Sobald ein Sperrschlüssel `monitors` berührt, endet die Funktion sofort, auch wenn die Policy nur anhängt (V4-N1).
    - Die Zuordnung zu den Laufzeitbefehlen (`policy.rs`: `LAYOUT`, `CONTAINER_PADDING`, `WORKSPACE_PADDING`, `WORKSPACES`) ist konsistent. `tiling` und `flip` haben keinen globalen Schlüssel und bleiben korrekt erhalten.
  - **Vertrauensprüfung:**
    - Ein Verzeichnis, das ungeschützt ist oder dessen Rechte nicht lesbar sind, gilt als `Unprotected`. Eine Datei im geschützten Verzeichnis, die sich nicht öffnen oder prüfen lässt, gilt als `Unreadable` (→ `LockAll`). Unter Unix ist auch „Datei existiert, Verzeichnis 0700“ ein `Unreadable`.
    - Die Begründung für „Rechte des Verzeichnisses unbekannt → ignorieren“ ist nachvollziehbar: Ein unprivilegierter Benutzer könnte `C:\ProgramData\Tessera` ohne MSI vorab anlegen und anderen den Zugriff entziehen, sonst wäre das ein benutzerübergreifender DoS. Die Folge zeigt V4-N2.
    - `File::open` fordert `GENERIC_READ` an, das `READ_CONTROL` einschließt. `GetSecurityInfo` am Handle ist damit möglich, und eine Datei ohne Leserecht scheitert schon beim Öffnen (→ `Unreadable`).
    - Unter Windows ist `real_dir` immer ein `\\?\`-Pfad und unterscheidet sich daher immer von `dir`; das Verzeichnis wird zweimal geprüft. Das ist harmlos, solange `GetNamedSecurityInfoW` diese Form annimmt (meines Wissens ja; unter Windows nicht getestet).
  - **Konfliktauflösung:**
    - Die Policy-Schicht wird immer zuletzt gemischt, entfernt werden nur Benutzereinträge. Die Reihenfolge der Kandidaten stellt sicher, dass eine für sich gültige Policy immer angewendet wird (Property-Test bestätigt).
    - Zeigt der Fehler auf den Teil der Policy, entfernt erst die Sektionsstufe etwas, also z. B. alle Benutzer-Hotkeys. Die Fehlermeldung nennt dabei die kollidierende Benutzerbindung. Das ist dokumentiert und vertretbar, aber grob.
  - **Hot-Reload:** `locks_beyond` vergleicht über `lock_covers` und `"*"`. Eine nachträglich unlesbare Policy führt so zu `LockAll`, eine reparierte Policy wird strikt angewendet. Die Bar lädt weiterhin strikt (`bar/src/platform/app.rs:1184`, V4-N4).
  - **FX:** Die Zuordnung Anfrage → Schlüssel ist erschöpfend. `SetPaused { paused: false }` bleibt erlaubt, und eine gesperrte Sektion (`wallpaper`) deckt ihre Schlüssel ab.
  - **IPC:**
    - Busy-Fallback: Nach 500 ms wird der private Name probiert. Fehlt er oder ist er unbrauchbar, wartet der Client bis zur Frist auf den Standardnamen. Ein bloß beschäftigter Server wird also nicht verlassen.
    - Ist das Prozess-Token nicht lesbar, prüft der Fallback nur den Owner der Pipe (V4-N3).
  - **Shell-Token:** Benutzer-SID und `TokenElevationTypeFull` werden am selben Prozess-Handle geprüft, das danach Parent wird (kein TOCTOU über die PID). Ein unaufgeteiltes, erhöhtes Token (eingebauter Administrator, UAC aus) wird akzeptiert. Das ist folgerichtig, denn dann ist auch der Daemon nie „unelevated“.
- **Aufräumen:** `crates/config/Cargo.toml` ist zurückgesetzt, `Cargo.lock` unverändert, der Produktcode unverändert. Neu sind nur `review-tests/phase-2-attempt-4.rs`, dieser Bericht und die Zeile in `README.md`. Das Target-Verzeichnis des Worktrees ist gelöscht.

## Stärken
- **Konsequent geschlossene Policy-Lücken:** Datei, Workspace-Werte, Session, Hot-Reload, FX und unbekannte Schlüssel folgen jetzt demselben Prinzip „lieber sperren als öffnen“. Jede Stelle ist dokumentiert und getestet.
- **Prüfung am Handle:** Sie beseitigt die TOCTOU-Klasse vollständig und unterscheidet sauber zwischen „ungeschützt“ und „nicht lesbar“.
- **Konfliktauflösung ohne Risiko für die Policy:** Nur Benutzereinträge fallen weg, jeder wird gemeldet, und die Fallback-Meldung listet sie auf.
- **Übernommene Reviewer-Tests:** Die Regressionssuiten enthalten auch die aufwendigen Rechte-Tests als `nobody`, die Link-Umschaltung und die Fuzz-/Property-Tests.
- **Erschöpfende Klassifikation auch für FX:** Ein neuer FX-Request kompiliert nicht, solange er nicht eingeordnet ist.
- **Lints:** clippy, rustdoc und fmt sind auf beiden Targets ohne Befund.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**V4-N1 – `[policy] append = ["monitors"]` schaltet die Workspace-Sperre aus**
- Fundstelle:
  - `crates/config/src/load.rs:896-898`: Frühausstieg, sobald ein Sperrschlüssel `monitors` berührt;
  - `load.rs:936-946`: `policy_locks` nimmt auch die `append`-Arrays auf;
  - Doku: `docs/configuration.md:81`.
- **BESTÄTIGT** (`review4_finding_appended_monitors_keep_user_workspace_overrides`). Die Policy setzt `[layout] default = "columns"`, `container_padding = 0`, `append = ["monitors"]` und einen eigenen `[[monitors]]`-Eintrag. Die Benutzerdatei setzt `[[monitors.workspaces]] name = "1", layout = "rows", container_padding = 40`.
  - Der Monitor des Benutzers bleibt erhalten (angehängt wird hinter ihm).
  - Workspace 1 läuft mit `rows` und Padding 40, ohne Warnung.
  - `workspace-layout 0 0 rows` und `container-padding 0 0 40` werden zur Laufzeit abgelehnt.
- Die Doku-Begründung „A policy that sets `[[monitors]]` itself decides the workspaces' values“ gilt nur, wenn die Policy das Array ersetzt.
- Niedrig, weil der Admin `monitors` ausdrücklich anhängen und zugleich Layout oder Paddings sperren muss. Die Wirkung beschränkt sich auf Layout, Paddings und Workspace-Listen.
- Fix: Nur dann früh aussteigen, wenn die Policy `monitors` ersetzt (gesetzt und nicht in `append`). Bei `append` die Einträge der unteren Schichten wie sonst bereinigen.

**V4-N2 – Ein Maschinenverzeichnis, dessen Rechte Benutzer nicht lesen dürfen, macht die Policy unwirksam (fail-open)**
- Fundstelle:
  - `crates/config/src/trust.rs:177-180`: Jeder Fehler von `verify_path(dir)`, auch `Check::Unknown`, wird zu `Refusal::Unprotected`.
  - Dokumentiert in `docs/configuration.md:160-161`.
  - Widerspruch zu `README.md:32-33` („a policy that cannot be applied — also one users may not read — fails closed“).
- **BESTÄTIGT** als Linux-Analogon (`review4_finding_hidden_machine_directory_fails_open`): Der Elternordner ist root 0700, der Maschinenordner und die Policy sind root-eigen, geladen wird als `nobody`.
  - Ergebnis: `error: None`, keine Sperren, der Benutzerwert gilt.
  - Die Warnung lautet „its permissions cannot be read (Permission denied)“.
- Windows (**VERMUTET**, gleicher Codepfad): Die naheliegende Art, die Policy zu verstecken, ist, den *Ordner* auf Administratoren und SYSTEM zu beschränken (`icacls C:\ProgramData\Tessera /inheritance:r /grant:r Administrators:(OI)(CI)F SYSTEM:(OI)(CI)F`).
  - Damit verlieren Benutzer auch `READ_CONTROL` auf den Ordner, und `GetNamedSecurityInfoW` scheitert. Die Policy wird für alle Standardbenutzer ignoriert.
  - Der Satz „The same holds when users may not even look into the protected directory“ (fail closed) trifft unter Windows nur auf die ungewöhnliche ACL „Rechte lesen ja, auflisten nein“ zu.
- Niedrig, weil das Verhalten dokumentiert und begründet ist (Schutz vor benutzerübergreifendem DoS bei Installation ohne MSI). Es widerspricht außerdem der dokumentierten Anforderung „Users must be able to read the machine files“.
- Fix:
  - README und Doku präzisieren.
  - Ein erhöhtes `tesserac check` sollte warnen, wenn `BUILTIN\Users` Ordner oder Dateien nicht lesen kann (Rückmeldung für den Admin beim Verteilen).
  - Optional ein Vertrauensanker, der fail-closed auch für diesen Fall erlaubt, z. B. ein vom MSI geschriebener HKLM-Schlüssel: Dann ist der Ordner sicher vom Installer angelegt.

**V4-N3 – Der Owner-Fallback in `verify_server` prüft die Integrität nicht**
- Fundstelle: `crates/ipc/src/security.rs:206-207`. Ist das Server-Token nicht lesbar, genügt `owner == me`.
- **VERMUTET** (nur Windows, Code gelesen). Szenario:
  - Ein Low-IL-Prozess desselben Benutzers besetzt den Standardnamen.
  - Er entzieht seinem eigenen Prozessobjekt per DACL `PROCESS_QUERY_LIMITED_INFORMATION`. Das geht über das Pseudo-Handle mit `WRITE_DAC`, das gleiche Label verletzt kein No-Write-Up.
  - `open_process_token` scheitert, der Fallback findet als Owner der Pipe den Benutzer und akzeptiert den Server. Die neue Integritätsprüfung (N8) läuft dann nicht.
  - `docs/ipc.md` beschreibt den Fallback als „for an elevated server whose token cannot be read“, der Code prüft aber keine Erhöhung.
- Folge: `tesserac`, Bar und Settings sprechen mit dem Besetzer (Spoofing oder DoS). Der Daemon selbst weicht korrekt auf den privaten Namen aus.
- Fix: Im Fallback nur `Administrators`/`SYSTEM` als Owner akzeptieren, denn ein nicht erhöhter Server desselben Benutzers hat immer ein lesbares Token. Alternativ das Mandatory Label der Pipe (`LABEL_SECURITY_INFORMATION`) lesen und mindestens „medium“ verlangen.

**V4-N4 – Der Hot-Reload der Bar lädt weiterhin strikt (vom Projekt eingeräumt)**
- Fundstelle: `crates/bar/src/platform/app.rs:1184` (`tessera_config::load`).
- Ein zur Laufzeit verteilter, nicht anwendbarer Policy-Teil für `[bar]` (z. B. eine feste Widget-Liste mit Tippfehler) wird in der Bar erst nach einem Neustart durchgesetzt. Bis dahin laufen die `command`-Widgets des Benutzers weiter.
- `docs/configuration.md` nennt für „the same rules“ nur `tessera-fx`; die Ausnahme für die Bar ist nicht dokumentiert.
- Fix: wie im Daemon und im FX-Dienst `load_with_fallback` plus `locks_beyond`; bis dahin die Ausnahme dokumentieren.

## Was für eine höhere Note nötig wäre
1. **Restlücken der Policy schließen:**
   - V4-N1: Workspace-Werte auch bei `append = ["monitors"]` bereinigen.
   - V4-N4: Die Bar lädt beim Reload mit Fallback.
   - Die zwei eingeräumten N1-Randfälle mit defekter Benutzerdatei: neue Sperren auf die laufende Konfiguration legen, statt die Benutzerdatei ganz wegzulassen.
2. **V4-N2:** README/Doku angleichen und eine Warnung im erhöhten `tesserac check`, wenn Benutzer die Maschinendateien nicht lesen können; optional ein HKLM-Vertrauensanker.
3. **V4-N3:** Den Owner-Fallback auf `Administrators`/`SYSTEM` beschränken oder das Integritätslabel der Pipe prüfen.
4. **Windows-CI:** Integrationstests für `open_machine_file` mit echter DACL (lesbar, unlesbar, Ordner ohne `READ_CONTROL`, Junction), für `verify_shell` und für die IPC-Fälle (Squatting mit `PIPE_BUSY`, Low-IL-Server).
5. **Konfliktauflösung feiner:** Zeigt der Fehler auf den Teil der Policy, die in der Meldung genannte Benutzerbindung entfernen statt der ganzen Sektion.

## Begründung der Note
Versuch 4 behebt beide mittleren und alle zehn niedrigen Befunde aus Versuch 3, jeweils mit Regressionstests, die großteils aus meinen Bestätigungstests hervorgegangen sind. Die neuen Mechanismen sind sorgfältig gebaut, und meine zwei Property-Tests mit je 1 000 Fällen fanden keinen Fehler:
- Workspace-Sperren für alle Schichten;
- Prüfung am Handle mit Unterscheidung „ungeschützt“/„nicht lesbar“;
- Konfliktauflösung, die die Policy nie schwächt;
- Fail-closed beim Hot-Reload in Daemon und FX;
- FX-Anfragen unter der Policy;
- Shell-Token- und Integritätsprüfung.

clippy, rustdoc und fmt sind auf beiden Plattformen sauber, und die Doku ist in allen betroffenen Abschnitten nachgezogen.

Die Schwelle verlangt „keine bekannten Kritisch/Hoch/Mittel-Bugs“, und ich habe keinen gefunden. Die vier verbleibenden Befunde sind niedrig:
- V4-N1 braucht eine ungewöhnliche Policy (`append` auf `monitors` plus Layout-Sperre).
- V4-N2 ist dokumentiert, begründet und widerspricht der dokumentierten Rechte-Anforderung.
- V4-N3 ist vermutet und setzt Code mit niedriger Integrität in der Benutzersitzung voraus.
- V4-N4 ist eingeräumt und betrifft nur die Bar bis zum nächsten Neustart.

Rechnerisch ergibt sich **8.695 ≈ 8.7**.

Höher als 8.7 ist nicht gerechtfertigt:
- Zwei der Befunde liegen genau an den Rändern der in Versuch 3 bemängelten Mechanismen (M1, M2). Das Policy-Versprechen des README gilt also noch nicht ausnahmslos.
- Die sicherheitsrelevanten Windows-Pfade (ACL am Handle, Shell-Token, Integrität, Pipe-Fallback) sind weiterhin nur gelesen, kompiliert und als reine Funktionen getestet.

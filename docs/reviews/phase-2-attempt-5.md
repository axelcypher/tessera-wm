# Review Phase 2 – Konfiguration, IPC, Common, CLI (Versuch 5, Nachtrag)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Nachtrags-Review der Korrekturen nach Versuch 4 (8.7) auf dem Stand `d247904` (Branch `dev`):
- `b4bb931`: V4-N1 (`[policy] append = ["monitors"]` schaltete die Workspace-Sperre aus);
- `673bd04`: V4-N2 (nur Doku), V4-N3 (Owner-Fallback der Server-Prüfung nur mit Integritätslabel
  ≥ medium, `object_integrity`), V4-N4 (Hot-Reload der Bar mit Fallback, `LoadedConfig::into_reload`);
- `f1c6798` (IPC-Teil) und `4a8e4e9`: eigener IPC-Namespace für Tests (`TESSERA_IPC_NAMESPACE`,
  `tessera_ipc::isolate`), ein ungültiger Wert ergibt einen abgeleiteten Namespace, nie die
  Standardnamen.

Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-2-attempt-5-ipc.rs`; zum Ausführen lagen sie vorübergehend als
`crates/ipc/tests/review_p2v5.rs` vor.

**Ergebnis:**
- **V4-N1, V4-N3 und V4-N4 sind behoben**, V4-N2 ist wie angekündigt nur in der Doku
  richtiggestellt (Verhalten unverändert, begründet).
- **V4-N3 ist unter echtem Windows Ende-zu-Ende bestätigt.** Meine Tests starten die Testdatei
  als Kindprozess mit **niedriger Integrität** (eigenes Token dupliziert, Label `S-1-16-4096`,
  `CreateProcessAsUserW`). Der Kind-Server legt eine Pipe im Test-Namespace an und entzieht auf
  Wunsch allen außer `SYSTEM` den Zugriff auf sein Prozessobjekt, sodass sein Token nicht lesbar
  ist. Ergebnisse:
  - Low-IL-Server mit lesbarem Token: abgelehnt (Token-Integrität);
  - Low-IL-Server mit verstecktem Token: **abgelehnt über den Owner-Fallback** („whose token
    cannot be read, with integrity label Some(Low)“); vor `673bd04` wäre er angenommen worden;
  - Medium-Server mit verstecktem Token: über den Fallback angenommen (Kontrollfall, zeigt, dass
    der Fallback-Pfad erreicht wird);
  - ein Low-IL-Prozess kann seiner Pipe **kein** Medium-Label geben, auch kein
    vererbungsbezogenes (`OICIIO`), weder allein noch vor einem Low-Label: `CreateNamedPipeW`
    schlägt fehl. Damit ist auch meine Vermutung widerlegt, das erste Label-ACE ohne Prüfung von
    `INHERIT_ONLY` ließe sich ausnutzen.
- **Die Test-Isolation hält:** Auf dem Rechner lief während des Reviews ein installiertes Tessera
  (Daemon, Bar, FX). Die Tests von `tessera-ipc`, `tessera-cli` und die IPC-Tests von
  `tessera-settings` meldeten trotzdem „not running“ bzw. erreichten nur ihre eigenen
  Test-Dienste.
- **Sicherheit des Namespace:** kein Missbrauch über Benutzergrenzen möglich (Begründung unten).
  Ein niedriger Befund zur Diagnose (P2v5-N1).

Keine kritischen, hohen oder mittleren Befunde.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.9 | V4-N1, V4-N3 und V4-N4 an der Ursache behoben; V4-N3 mit echten Low-IL-Prozessen nachgewiesen, alle Fehlerfälle fail-closed (Owner nicht lesbar → Fehler, Label nicht lesbar → abgelehnt). Namespace: Standardnamen nur ohne Variable, ungültige Werte nie Standard, keine Pfad-Traversal-Möglichkeit. Abzug: V4-N2 bleibt (bewusst) fail-open, die Windows-Pfade der Policy (`open_machine_file`) sind weiter nicht integrationsgetestet. |
| Feature-Vollständigkeit | 20 % | 9.0 | Bar jetzt wie Daemon und FX fail-closed beim Reload; getrennte Namespaces für Tests und Entwicklung. Unverändert offen: Warnung im erhöhten `tesserac check` bei für Benutzer unlesbaren Maschinendateien, HKLM-Vertrauensanker (V4-N2). |
| Testqualität & Abdeckung | 15 % | 8.8 | Neue Tests für `append`, `into_reload`, Label-Lesen (Event-Objekte mit SDDL), die reine Fallback-Entscheidung, Namespaces (gültig, ungültig, abgeleitet, Standardname als Regressionstest) und Isolation (Settings, CLI, IPC). Lücke: Kein Test im Repository übt `verify_server` mit einem echten Low-IL-Server aus; meine Datei zeigt, dass das auf `windows-latest` ohne Rechte geht. |
| Performance / geringe Last | 10 % | 8.6 | Unverändert. `object_integrity` läuft nur im seltenen Fallback; der Namespace wird einmal pro Prozess bestimmt (`OnceLock`). |
| Codequalität | 10 % | 8.9 | Saubere Trennung von Entscheidung (`owner_fallback_accepts`, rein, getestet) und Windows-Abfrage; `SAFETY`-Kommentare vollständig; `LocalFree` genau einmal; FNV-1a statt `RandomState` für einen prozessübergreifend stabilen Namen. clippy `-D warnings` sauber. Kleinigkeit: `object_integrity` prüft `INHERIT_ONLY_ACE` nicht (nicht ausnutzbar, s. o.). |
| Dokumentation | 10 % | 8.8 | README und `configuration.md` sagen jetzt genau, welche unlesbare Policy fail-closed ist und dass man die Datei statt des Ordners sperren muss; `ipc.md` beschreibt Fallback und Namespace; die Bar steht im Satz zu „the same rules“. Abzug: P2v5-N1 (Wirkung der Variable in Release-Builds nicht erwähnt). |

Rechnung: 0.35·8.9 + 0.20·9.0 + 0.15·8.8 + 0.10·8.6 + 0.10·8.9 + 0.10·8.8
= 3.115 + 1.800 + 1.320 + 0.860 + 0.890 + 0.880 = **8.865 ≈ 8.9**

## Status der Befunde aus Versuch 4
| ID | Befund | Status | Beleg |
|---|---|---|---|
| V4-N1 | `append = ["monitors"]` schaltet die Workspace-Sperre aus | **behoben** | `crates/config/src/load.rs:911-928` (`replaces_monitors`, `:919-922`, nur, wenn die Policy `monitors` setzt und nicht anhängt), `:982-985` (`appended` aus `PolicyUse::Apply`). Regressionstest `crates/config/tests/review_p2v4.rs` (grün). `docs/configuration.md:85-88` angepasst. |
| V4-N2 | Für Benutzer unlesbarer Maschinenordner → Policy ignoriert | **dokumentiert, Verhalten bewusst unverändert** | `README.md:60-62`, `docs/configuration.md:166-172` (Datei statt Ordner sperren, `icacls`-Beispiel). Offen wie angekündigt: Warnung im erhöhten `tesserac check`, HKLM-Vertrauensanker. |
| V4-N3 | Owner-Fallback ohne Integritätsprüfung | **behoben, unter Windows Ende-zu-Ende bestätigt** | `crates/ipc/src/security.rs:179-226` (`object_integrity`), `:236-238` (`owner_fallback_accepts`), `:276-293` (Fallback in `verify_server`). Unit-Tests `integrity_labels_of_objects_are_read`, `owner_fallback_checks_the_label_of_the_users_pipes`; meine sechs Prozess-Tests (s. u.) grün. |
| V4-N4 | Hot-Reload der Bar lädt strikt | **behoben** | `crates/bar/src/platform/app.rs:1182-1203` (`load_with_fallback` + `into_reload`, laufende Sperren werden nach jedem angewandten Reload nachgeführt), `crates/config/src/load.rs:218-233` (`into_reload`, Funktion ab `:227`, gleiche Regel wie Daemon `manager.rs:1438` und FX `control.rs:181`). Test in `review_p2v4.rs`. Unter Windows nicht ausgeführt (UI). |

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `d247904`.
- **Toolchain:** `cargo +1.97.0`, Windows 11 (MSVC), Prozess mit mittlerer Integrität.
- **clippy:** `cargo +1.97.0 clippy -p tessera-config -p tessera-ipc -p tessera-cli -p tessera-bar --all-targets --locked -- -D warnings` → sauber.
- **Tests:** `cargo +1.97.0 test -p tessera-config -p tessera-ipc -p tessera-cli -p tessera-bar --locked` → **600 bestanden**, 0 fehlgeschlagen, 3 ignoriert (Linux-Hilfstests in `review_p2v3.rs`). Darunter die Windows-Pipe-Tests (`windows_pipe.rs`) und die CLI-Tests mit Test-Daemon im Namespace.
- `cargo +1.97.0 test -p tessera-settings --test ipc_isolation` und `--lib backend::ipc` → grün, **während das installierte Tessera lief** (`tessera`, `tessera-bar`, `tessera-fx` in der Prozessliste): Die Einstellungen erreichten nur den Test-Daemon und den Test-FX-Dienst ihres Namespace.
- **Isolation vorher geprüft (Code):** `namespace()` ist in den Unit-Tests von `tessera-ipc` immer isoliert (`cfg!(test)`); `windows_pipe.rs` ruft `isolate()` vor jedem Endpunkt; `robustness.rs` ist nur Unix; die CLI-Tests setzen `NAMESPACE_ENV` für jeden Kindprozess; `settings/src/backend/ipc.rs:71` verweigert unter `cfg(test)` jede Verbindung ohne Isolation; `ipc_isolation.rs` isoliert vor dem ersten Endpunkt. Fest verdrahtete Standardnamen kommen nur in String-Vergleichen vor (`lib.rs:467`, `:490`).
- **Eigene Tests** (`review-tests/phase-2-attempt-5-ipc.rs`, vorübergehend `crates/ipc/tests/review_p2v5.rs`, danach entfernt), alle im Namespace des Tests (`isolate()`, Dienst `rv5-<pid>-<fall>`, geprüft, dass der Pfad keinen Standardnamen trägt):
  - `medium_server_is_accepted` – grün;
  - `medium_server_with_hidden_token_is_accepted_by_the_owner_fallback` – grün;
  - `low_server_is_refused` – grün;
  - `low_server_with_hidden_token_is_refused` – grün (V4-N3);
  - `low_server_cannot_label_its_pipe_medium` – grün (`CreateNamedPipeW` scheitert, Exit 20);
  - `low_server_with_an_inherit_only_medium_label_is_refused` – grün: `S:(ML;OICIIO;NW;;;ME)(ML;;NW;;;LW)` und `S:(ML;OICIIO;NW;;;ME)` scheitern beim Anlegen, eine Pipe ohne eigenes Label bekommt automatisch „Low“ und wird abgelehnt.
- **Code gelesen:** die Diffs von `b4bb931`, `673bd04`, `f1c6798` (IPC, CLI, Settings-Adapter), `4a8e4e9`; dazu `client.rs` (`open`, `connect`, Ausweichname), `security.rs` (`verify_server`), `common/src/instance.rs` (Instanz-Sperre).

## Sicherheitsanalyse `TESSERA_IPC_NAMESPACE`
- **Wer kann den Namen beeinflussen?** Nur wer die Umgebung des Prozesses setzt: der Benutzer selbst (Shell, `HKCU\Environment`) oder ein Elternprozess. Ein Prozess eines anderen Benutzers kann das nicht. Ein Sandbox-Prozess (Low IL) kann `HKCU\Environment` nicht schreiben; startet er `tesserac` mit eigener Variable, ändert das nur dessen eigene Verbindung, und jeder Server, den er selbst bereitstellt, wird abgelehnt (Tests oben).
- **Die Prüfungen hängen nicht am Namen:** `verify_server` (Benutzer-SID, Integrität, Owner + Label), die DACL der Server-Pipe, die Prüfung des Clients im Daemon und das Ablehnen gefährlicher Befehle von nicht erhöhten Clients gelten für jeden Namen gleich. Der Namespace eröffnet also keinen neuen Weg über eine Rechtegrenze.
- **Kein Pfad-Missbrauch:** gültig sind nur `[A-Za-z0-9_-]{1,64}`; alles andere wird zu `invalid-<FNV-1a>` (`lib.rs:311-322`, `namespace_for`). Ein Wert mit `..`, `\` oder `:` erreicht weder einen anderen Pipe-Namen noch eine andere Datei für den privaten Namen (`private_name_file`, `lib.rs:411-412`).
- **Kein zweiter Daemon:** Die Instanz-Sperre liegt im Datenordner und ist nicht namensgebunden (`crates/common/src/instance.rs:36-38`); ein `tesserac start` mit anderem Namespace startet kein zweites Tessera.
- **Gleicher Benutzer, mittlere Integrität:** Ein solcher Prozess kann über die Variable alle neu gestarteten Tessera-Programme in einen Namespace legen, den er selbst bedient. Das kann er ohnehin auf andere Weise (Konfiguration ändern, Programme ersetzen); `verify_server` lässt Prozesse desselben Benutzers mit mittlerer Integrität bewusst zu. Kein Befund.

## Stärken
- **V4-N3 sauber und überprüfbar gelöst:** Die Entscheidung ist eine reine Funktion, die Windows-Abfrage klein und fail-closed. Die Annahme dahinter (ein Low-IL-Prozess kann das Label seiner Objekte nicht anheben) habe ich mit echten Prozessen bestätigt.
- **Test-Isolation durchdacht:** Standardnamen nur ohne Variable; ungültige Werte führen nie zurück auf die Standardnamen; Parent und Kind treffen sich auch bei ungültigem Wert (stabiler Hash); die Settings-Bibliothek verweigert in Tests jede Verbindung ohne Isolation.
- **V4-N1 an der Ursache:** Die Unterscheidung „ersetzen oder anhängen“ steckt dort, wo sie entschieden wird.
- **V4-N4 gleichförmig:** Bar, Daemon und FX folgen jetzt derselben Regel; `into_reload` macht sie als Funktion der Config-Crate wiederverwendbar.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P2v5-N1 – Der IPC-Namespace wirkt auch in Release-Builds, ohne dass Fehlermeldungen oder Doku das erwähnen**
- Fundstellen: `crates/ipc/src/lib.rs:287-293` (`NAMESPACE_ENV`), `:326-331` (`namespace()` ohne Beschränkung auf Debug-Builds, anders als `TESSERA_MACHINE_HOME`, `crates/config/src/paths.rs:101-103`); `crates/ipc/src/client.rs:33` und `crates/cli/src/main.rs:340` („is not running (start it with `tesserac start`)“); `docs/ipc.md:44-51` („tests and development“).
- Szenario: Ein Entwickler setzt die Variable in seinem Profil oder `HKCU\Environment`. Tessera läuft über den Autostart ohne sie, `tesserac`, die Einstellungen und neu gestartete Programme mit ihr: alle melden „Tessera is not running“, `tesserac start` endet mit „already running“ (Instanz-Sperre). Nichts weist auf die Variable hin.
- Keine Sicherheitslücke (siehe Analyse oben), nur Diagnose.
- Fix: Die Meldung „not running“ um den Namespace ergänzen, wenn einer gesetzt ist (z. B. „in IPC namespace `dev`“), und in `docs/ipc.md` sagen, dass die Variable für alle Builds gilt. Alternativ (wie `TESSERA_MACHINE_HOME`) nur Debug-Builds; das nähme aber den Release-Property-Tests und Release-CLI-Tests ihre Isolation.

**Hinweise (kein Befund)**
- `object_integrity` nimmt das erste Label-ACE ohne Blick auf `INHERIT_ONLY_ACE` (`security.rs:203-219`). Nicht ausnutzbar, weil Windows Low-IL-Prozessen jedes Medium-Label verweigert (getestet); ein `continue` für reine Vererbungs-ACEs wäre dennoch die genauere Lesart.
- `docs/ipc.md` nennt den Owner-Fallback weiter „for an elevated server whose token cannot be read“; das stimmt jetzt, weil ein nicht erhöhter Server desselben Benutzers nur mit lesbarem Token oder mit Medium-Label durchkommt.

## Was nur unter echtem Windows prüfbar ist
- **Geprüft in diesem Review:** `verify_server` mit Low-IL-Servern (lesbares und verstecktes Token), Label-Anhebung, Kontrollfall Medium; Namespace-Isolation gegen ein laufendes Tessera.
- **Weiter offen:** erhöhter Daemon mit Owner `Administrators` gegenüber einem nicht erhöhten Client (der eigentliche Zweck des Fallbacks; bräuchte einen erhöhten Testprozess), `open_machine_file` mit echten DACLs (lesbar, unlesbar, Ordner ohne `READ_CONTROL`, Junction), `verify_shell`, `PIPE_BUSY`-Squatting durch einen anderen Benutzer, der Hot-Reload der Bar mit einer zur Laufzeit verteilten Policy.

## Begründung der Note
Alle vier niedrigen Befunde aus Versuch 4 sind bearbeitet: drei im Code an der Ursache, einer wie
angekündigt in der Doku. Die sicherheitsrelevante Änderung (V4-N3) ist korrekt, fail-closed und
in diesem Review erstmals mit echten Prozessen niedriger Integrität nachgewiesen, einschließlich
des Versuchs, das Label anzuheben. Die Test-Isolation über Namespaces ist sauber gebaut und schützt
nachweislich ein laufendes Tessera; sie öffnet keinen Weg über eine Rechtegrenze. Neu ist nur ein
niedriger Diagnose-Befund.

Rechnerisch **8.865 ≈ 8.9**. Höher nicht, weil V4-N2 bewusst fail-open bleibt und die übrigen
Windows-Sicherheitspfade (Policy-DACLs, Shell-Token, erhöhter Server) weiterhin nur gelesen und als
reine Funktionen getestet sind. **BESTANDEN.**

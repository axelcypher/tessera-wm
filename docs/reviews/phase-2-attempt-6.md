# Review Phase 2 – Konfiguration, IPC, Common, CLI (Versuch 6, Nachprüfung: P2v5-N1)
**Note: 9.0 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung

Nachprüfung der Korrekturen nach Versuch 5 (8.9) auf dem Stand `9ae6702` (Branch `dev`):

- **`11e3945` (P2v5-N1):**
  - `tessera_ipc::current_namespace()` und `namespace_note()` (`crates/ipc/src/lib.rs:333-351`).
  - Der gesetzte Namespace erscheint in `ClientError::NotRunning` (`crates/ipc/src/client.rs:34`)
    und in der CLI: „not running“ mit Exit-Code 3 (`crates/cli/src/main.rs:337-352`), ein
    gescheitertes `tesserac start` (`:642-648`).
  - Ebenso in den Einstellungen (`IpcError::NotRunning`, Status-Plakette;
    `crates/settings/src/backend/ipc.rs:44`, `:67-71`, `ui/mod.rs:193-195`) und im Log der
    Leiste (`crates/bar/src/connection.rs:79-87`).
  - Doku: `docs/ipc.md:53-60`.
  - Die Prozess-Tests des Reviewers sind übernommen (`crates/ipc/tests/review_p2v5.rs`); die vier
    mit Kindprozessen niedriger Integrität sind `#[ignore]`.
- **`5f0c879`:** Korrektur des `thiserror`-Formats (benanntes Argument `note`).
- **`9e84a6e`:** Die Config-Tests leeren ihre temporären Verzeichnisse vorher, weil Windows
  Prozess-IDs schnell wiederverwendet.

Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-2-attempt-6-cli.rs`; zum Ausführen lagen sie vorübergehend als
`crates/cli/tests/review_p2v6.rs` vor.

**Ergebnis:**
- **P2v5-N1 ist behoben.**
  - Jede „not running“-Meldung, die ein Benutzer sieht, nennt den Namespace, wenn einer
    gesetzt ist; ohne Variable bleibt der Text unverändert.
  - Die CLI empfiehlt im Namespace nicht mehr `tesserac start`, sondern das Entfernen der
    Variable. Ein gescheitertes `start` erklärt die Instanz-Sperre.
  - Der CLI-Test prüft Text und Exit-Code 3 im Test-Namespace.
  - `docs/ipc.md` sagt, dass die Variable für alle Builds gilt.
- **Die übernommenen Prozess-Tests** laufen: die zwei mit gewöhnlichen Kindprozessen in jedem
  Lauf, die vier mit Low-IL-Kindprozessen auf ausdrücklichen Aufruf. Ich habe sie alle
  ausgeführt; sie sind isoliert (Dienst `rv5-<pid>-<fall>` im Namespace des Tests, geprüft gegen
  die Standardnamen).
- **`9e84a6e`** ist richtig: Alle betroffenen Verzeichnisnamen sind je Test eindeutig (19
  Namen in `load.rs`, keiner doppelt). Das Löschen trifft also keinen parallel laufenden Test
  desselben Prozesses.
- **Neu ist ein niedriger Befund (P2v6-N1):** In der Meldung eines gescheiterten
  `tesserac start` im Namespace steht mitten im Satz eine Folge von 14 Leerzeichen.

Keine kritischen, hohen oder mittleren Befunde.

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 9.0 | <ul><li>`namespace_note` ruft `namespace()` auf und legt damit den Namespace fest. In den Produktprogrammen ist er an dieser Stelle schon durch den Verbindungsversuch festgelegt.</li><li>In den Einstellungen isoliert der Wrapper unter `cfg(test)` vorher (`backend/ipc.rs:66-70`), sodass eine Meldung im Test nie die Standardnamen festlegt. Das ist richtig bedacht.</li><li>Ohne Variable sind alle Texte unverändert (`note_for(None)` ist leer, getestet).</li><li>Die Aussage zu `tesserac start` stimmt: Die Instanz-Sperre (`common/src/instance.rs:35-37`) liegt im Datenverzeichnis und hängt nicht vom Namespace ab. Ein zweites `tessera.exe` im Namespace endet also mit „already running“, die CLI wartet 5 s und meldet den Namespace.</li><li>V4-N3 mit den übernommenen Low-IL-Tests erneut grün.</li></ul>**Abzüge:** <ul><li>Wie in Versuch 5: V4-N2 bleibt bewusst fail-open; die Windows-Pfade der Policy sind nicht integrationsgetestet.</li></ul> |
| Feature-Vollständigkeit | 20 % | 9.1 | <ul><li>Der Namespace erscheint in CLI, Einstellungen (Fehlertexte und Plakette) und im Log der Leiste. Die CLI schlägt im Namespace etwas anderes vor als ohne.</li><li>Die Leiste zeigt den Namespace nur im Log, nicht im Tooltip des Workspaces-Widgets (`bar/src/widget.rs:620`). Die Doku sagt genau das („in its log“), daher kein Befund.</li></ul>**Unverändert offen:** Warnung im erhöhten `tesserac check` bei für Benutzer unlesbaren Maschinendateien, HKLM-Vertrauensanker (V4-N2). |
| Testqualität & Abdeckung | 15 % | 9.0 | <ul><li>Neu: `not_running_names_the_namespace` (IPC: Text mit und ohne Namespace und `ClientError`), Erweiterung von `commands_need_a_running_daemon` (CLI, echter Binärlauf im Test-Namespace: Namespace genannt, kein „tesserac start“).</li><li>Übernommen: `review_p2v5.rs` mit `// SAFETY:`-Kommentaren statt eines erlaubten Lints. Die Lücke aus Versuch 5 (kein Test im Repository übt `verify_server` mit echtem Low-IL-Server aus) ist auf Abruf geschlossen.</li></ul>**Abzüge:** <ul><li>Die Low-IL-Tests laufen nicht in CI, obwohl Versuch 5 zeigte, dass sie auf `windows-latest` ohne Rechte gehen. Begründung im Kopf der Datei („run on purpose“).</li><li>Der Text des gescheiterten `start` im Namespace ist ungetestet; der Fehler P2v6-N1 ist so durchgerutscht.</li></ul> |
| Performance / geringe Last | 10 % | 8.6 | Unverändert. Die Plakette der Einstellungen ruft `namespace_note()` je Frame auf, solange der Daemon nicht läuft. Das ist ein `OnceLock`-Zugriff und ein kleines `format!`, vernachlässigbar. |
| Codequalität | 10 % | 8.9 | <ul><li>`note_for` ist rein und getestet; `current_namespace` legt wie `namespace` fest und sagt das im Doc-Kommentar.</li><li>Clippy `-D warnings` und Formatierung sind sauber.</li></ul>**Abzüge:** <ul><li>P2v6-N1: Ein String-Literal ist ohne `\`-Fortsetzung umbrochen (`cli/src/main.rs:646`).</li><li>`5f0c879` musste einen Commit reparieren, der nicht kompilierte. Auf `dev` liegt `11e3945` damit als nicht baubarer Zwischenstand (stört `git bisect`).</li></ul> |
| Dokumentation | 10 % | 9.1 | <ul><li>`docs/ipc.md:53-60` erklärt das Szenario aus Versuch 5 vollständig: Variable im Profil, Tessera ohne sie gestartet, Text der Meldung, `start` scheitert an der Instanz-Sperre, Lösung.</li><li>Der CHANGELOG ist ergänzt.</li></ul>**Kleinigkeit:** Die Zeilen `ipc.md:53-54` sind länger als die übrigen (Umbruch bei etwa 110 Zeichen). |

Rechnung: 0.35·9.0 + 0.20·9.1 + 0.15·9.0 + 0.10·8.6 + 0.10·8.9 + 0.10·9.1
= 3.150 + 1.820 + 1.350 + 0.860 + 0.890 + 0.910 = **8.980 ≈ 9.0**

## Status der Befunde aus Versuch 5

| ID | Befund | Status | Beleg |
|---|---|---|---|
| P2v5-N1 | IPC-Namespace wirkt in Release-Builds, ohne dass Meldungen oder Doku es sagen | **behoben** (Rest P2v6-N1, kosmetisch) | <ul><li>`ipc/src/lib.rs:333-351`, `client.rs:34`.</li><li>`cli/src/main.rs:337-352` (Exit-Code 3 unverändert), `:642-648`.</li><li>`settings/src/backend/ipc.rs:44`, `:67-71`, `ui/mod.rs:193-195`; `bar/src/connection.rs:79-87`.</li><li>`docs/ipc.md:53-60`.</li><li>Tests `not_running_names_the_namespace`, `commands_need_a_running_daemon` grün.</li></ul> |
| Hinweis V5 | `object_integrity` prüft `INHERIT_ONLY_ACE` nicht | unverändert (kein Befund) | Nicht ausnutzbar: `low_server_with_an_inherit_only_medium_label_is_refused` ist erneut grün. |
| V4-N2 | Unlesbarer Maschinenordner → Policy ignoriert | unverändert, bewusst | Nicht Gegenstand. |

## Ausgeführte Prüfungen

- **Stand:** Worktree per `git reset --hard dev` auf `9ae6702`.
- **Toolchain:** `cargo +1.97.0`, Windows 11 (MSVC), Prozess mit mittlerer Integrität.
- **clippy:** `cargo +1.97.0 clippy -p tessera-settings -p tessera-common -p tessera-cli -p tessera-ipc -p tessera-bar -p tessera-config --all-targets --locked -- -D warnings` → sauber; `cargo +1.97.0 fmt --all -- --check` → sauber.
- **Tests:** `cargo +1.97.0 test -p tessera-settings -p tessera-common -p tessera-cli -p tessera-ipc -p tessera-bar -p tessera-config --locked --no-fail-fast` → 940 Tests der Projekt-Suites grün, 0 rot, 10 ignoriert; dazu meine vorübergehend eingehängten Tests (aller vier Berichte) 9 grün, 1 rot (P2v6-N1). Darunter `tessera-ipc` (27 Unit-Tests, `review_p2v5` 2 grün und 5 ignoriert, `windows_pipe` 5) und `tessera-cli` (24 Unit-Tests, `cli.rs` 18).
- **Low-IL-Tests:** `cargo +1.97.0 test -p tessera-ipc --test review_p2v5 -- --ignored --skip rv5_child_server` → 4 grün (0,31 s): `low_server_is_refused`, `low_server_with_hidden_token_is_refused`, `low_server_cannot_label_its_pipe_medium`, `low_server_with_an_inherit_only_medium_label_is_refused`.
- **Isolation vorher geprüft (Code):**
  - `review_p2v5.rs:225-231`: `isolate()` vor jedem Endpunkt, Pfad gegen `\pipe\tessera-wm-`/`-fx-` geprüft; das Kind bekommt den Pfad als Argument.
  - Die CLI-Tests setzen `NAMESPACE_ENV` für jeden Kindprozess (`cli/tests/cli.rs:50`).
  - Die Einstellungen verweigern unter `cfg(test)` jede Verbindung ohne Isolation (`backend/ipc.rs:79-84`).
  - Während des Laufs lief das installierte Tessera; erreicht wurde nur der eigene Namespace.
- **Eigener Test** (`review-tests/phase-2-attempt-6-cli.rs`):
  `bug_the_start_message_has_no_run_of_spaces` rot (P2v6-N1). Er prüft den Quelltext, weil
  ein echter Lauf `tessera.exe` starten müsste.
- **`9e84a6e` gelesen:** sechs Stellen in `community.rs`, `load.rs`, `trust.rs` und
  `validate.rs`; alle Verzeichnisnamen sind je Test eindeutig (`tmp(name)` mit 19 verschiedenen
  Namen; die übrigen mit eigenem Präfix).

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

**P2v6-N1 – Meldung eines gescheiterten `tesserac start` im Namespace mit 14 Leerzeichen mitten im Satz** — BESTÄTIGT (Quelltext-Test)
- **Fundstelle:** `crates/cli/src/main.rs:646`:
  `"… may be running already (only              one runs per user), see the log …"`.
  Das Literal wurde ohne `\`-Fortsetzung umbrochen; rustfmt hat die Einrückung als Teil des
  Strings stehen lassen.
- **Folge:** nur Optik. Die Meldung erscheint genau in dem Fall, für den der Befund P2v5-N1
  gedacht war (vergessene Variable).
- **Test:** `review-tests/phase-2-attempt-6-cli.rs`, `bug_the_start_message_has_no_run_of_spaces`.
- **Fix:** `(only \` und neue Zeile `one runs per user)`, oder den Satz kürzen. Dazu einen Test
  für den Text, z. B. eine reine Funktion für die Meldung.

## Was nur unter echtem Windows prüfbar ist

- **Geprüft in diesem Review:** die Meldungen im Test-Namespace (CLI-Binärlauf), `verify_server`
  mit Low-IL-Servern (übernommene Tests), Isolation gegen ein laufendes Tessera.
- **Nicht geprüft** (Vorgabe: keine Tessera-Programme starten): `tesserac start` im Namespace
  neben einem laufenden Tessera, also der Text nach 5 s Warten und der Eintrag „already running“
  im Log des zweiten `tessera.exe`.
- **Weiter offen aus Versuch 5:** erhöhter Daemon gegenüber einem nicht erhöhten Client,
  `open_machine_file` mit echten DACLs, `verify_shell`, `PIPE_BUSY`-Squatting durch einen anderen
  Benutzer, Hot-Reload der Leiste mit einer zur Laufzeit verteilten Policy.

## Begründung der Note

Der Diagnose-Befund aus Versuch 5 ist gründlich behoben: alle sichtbaren „not running“-Texte,
ein passender Vorschlag statt `tesserac start`, eine Erklärung für das gescheiterte `start` und
genaue Doku. Die Prozess-Tests des Reviewers sind im Repository. Neu ist nur ein kosmetischer
Fehler in genau der neuen Meldung.

Rechnerisch **8.980 ≈ 9.0**. Höher nicht, weil V4-N2 bewusst fail-open bleibt, die Low-IL-Tests
nicht in CI laufen und die übrigen Windows-Sicherheitspfade weiter nur gelesen sind.
**BESTANDEN.**

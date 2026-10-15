# Review Phase 7 – Dokumentation, CI, Release und Paketierung (Versuch 4, Nachtrag: Korrekturen P7v3-N1 bis N5)
**Note: 9.0 / 10** — **BESTANDEN** (Schwelle 8.5)

## Gegenstand und geprüfter Stand

Geprüft wurde `dev` auf `d247904` (eigener Worktree, per `git reset --hard dev`). Gegenstand sind
die drei Korrektur-Commits nach Versuch 3 und ihre Wechselwirkungen:

- `b68402c` (P7v3-N1, Teil von N5):
  - `ui::unsaved_input` ist die eine Prüfung für normales Schließen und Schließen durch einen
    Installer: ungespeicherte Änderungen, nicht angewandter TOML-Text, getippte
    Tastenkombinationen und vollständige neue Bindungen (`hotkeys_page::has_uncommitted_keys`).
  - Der Zustand wird nach jedem Frame an `SessionEnd` gemeldet, sodass schon
    `WM_QUERYENDSESSION` ablehnt.
  - `SessionEnd::take_close` liest den gemeldeten Zustand erneut.
  - Ein Installer-Schließen läuft über `close_requests`: im nächsten Frame auf dem UI-Thread
    `commit_typed_keys` und `unsaved_input` mit dem aktuellen Zustand; bei offenen Eingaben
    `CancelClose` und der Hinweis `INSTALLER_WAITS`.
  - `register_restart` läuft nach dem Start des Loggings, warnt bei Fehlern und registriert keine
    Befehlszeile ab `RESTART_MAX_CMD_LINE` (1024 UTF-16-Einheiten mit NUL).
- `2a76c80` (P7v3-N3, Teil von N5): `without_verbatim_prefix` bildet `\\?\UNC\` auf `\\` ab;
  ARM64-Hosts suchen auch das x64-`rc.exe`; Fehlertexte zeigen Pfade wie geschrieben.
- `39b9248` (P7v3-N4, N2):
  - Job `attest` im Release-Workflow mit `actions/attest-build-provenance`;
  - Doku zum erzwungenen Herunterfahren und zum fremden Installer;
  - CHANGELOG.

Kriterien, Gewichte und Strenge sind die aus den Versuchen 1 bis 3. Am Produktcode habe ich
nichts geändert. Meine Tests liegen in `review-tests/phase-7-attempt-4-settings.rs`,
`review-tests/phase-7-attempt-4-build.rs` und `review-tests/phase-7-attempt-4-rm.ps1`.

### Zusammenfassung

- **Alle fünf Befunde aus Versuch 3 sind behoben.**
- **N1 (Kern):** Die doppelte Prüfung hält.
  - Der Wettlauf zwischen dem Thread des versteckten Fensters (`session-end`, eigener Thread
    mit eigener Nachrichtenschleife) und dem UI-Frame ist jetzt zweistufig abgesichert:
    `take_close` liest den zuletzt gemeldeten Zustand, `close_requests` prüft im darauf
    folgenden Frame mit dem aktuellen Zustand.
  - Mit dem echten Restart Manager nachgeprüft: Lehnt der UI-Thread nach der Zustimmung ab,
    liefert `RmShutdown` nach 30,2 s `ERROR_FAIL_SHUTDOWN`; der Prozess läuft weiter, und der
    10-s-Notausgang feuert nicht. Nichts hängt dauerhaft.
- **Neu ist ein niedriger Befund dazu (P7v4-N1):** Lehnt der UI-Thread ab und speichert der
  Benutzer innerhalb der 10 s, beendet der weiterhin wartende Notausgang den Prozess doch. Das
  ist ohne Datenverlust, aber anders als Hinweis und Doku sagen. Belegt: `RmShutdown` 0 nach
  10,2 s, Exit-Code 0.
- **Workflow:**
  - `permissions` stehen nur im Job; die Bedingung ist richtig.
  - Beide Pins sind gegen GitHub geprüft (`v4.2.2` → `4d10147…`, intern `actions/attest` per
    SHA).
  - `actionlint` 1.7.12 findet nichts.
  - Das Repository ist derzeit privat, der Job läuft also noch nie.
- **Neu, niedrig (P7v4-N2):** Die Doku verspricht mit `gh attestation verify --repo` mehr, als der
  Befehl prüft (Workflow und Tag).

## Bewertung nach Kriterien

| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Doku: Vollständigkeit & Genauigkeit | 30 % | 9.0 | **Stark:** <ul><li>`settings.md:491-499` zählt genau auf, was ein Installer-Schließen aufhält, und nennt das erzwungene Herunterfahren.</li><li>`installation.md:282-293` beschreibt `MSIRMSHUTDOWN=1` (etwa 30 s; meine Probe in Versuch 3: 30,1 s) und das Teil-Schließen von Bar oder fx durch fremde Installer, mit Ausweg im Tray-Menü.</li><li>`releasing.md:79-101` (neu „Build provenance“) ist sachlich: Sigstore, nur öffentliche Repos, `publish` hängt nicht davon ab, manueller Lauf attestiert nichts.</li><li>Alle neuen Anker lösen auf.</li><li>Das Modul-Doc von `session_end.rs` beschreibt den Ablauf über zwei Threads zutreffend.</li></ul>**Abzüge:** <ul><li>`installation.md:97-99` und `releasing.md:91-92`: „proves that the file was built by the release workflow … from the tagged commit“. `--repo` prüft nur das Repository (P7v4-N2).</li><li>`settings.md:495-496` und `strings.rs:125-126` sagen „close the window and retry in the installer“; nach dem Speichern kann der Notausgang das Fenster aber selbst schließen (P7v4-N1).</li></ul> |
| CI-Qualität | 20 % | 9.3 | **Stark:** <ul><li>Job `attest` (`release.yml:198-219`): `permissions` nur im Job (`contents: read`, `id-token: write`, `attestations: write`), global bleibt `contents: read`. Mehr braucht die gepinnte Version nicht: `artifact-metadata` nur mit `push-to-registry`, laut `action.yml` der gepinnten Version.</li><li>Bedingung `github.event_name == 'push' && github.ref_type == 'tag' && github.event.repository.private == false` ist richtig: kein Lauf bei `workflow_dispatch`; `needs: package`, damit auch nicht bei einem Tag außerhalb von `main`.</li><li>Pinning-Konvention eingehalten: SHA mit Versionskommentar. `v4.2.2` zeigt per GitHub-API auf `4d101475…`; die Aktion ruft intern `actions/attest@508db95… # v4.2.1` ebenfalls per SHA auf.</li><li>`download-artifact` mit demselben Pin wie in `publish`.</li><li>`actionlint` 1.7.12 (Prüfsumme gegen die Release-Datei geprüft): keine Befunde in allen drei Workflows.</li></ul>**Abzüge:** <ul><li>Der Job ist ungetestet und bleibt es, solange das Repository privat ist (per API: `private: true`).</li><li>Die Aktion ist seit v4 nur noch eine Hülle um `actions/attest`; ihr README empfiehlt für Neues `actions/attest`. Kosmetisch.</li></ul> |
| Release/Paketierung | 20 % | 9.0 | **Stark:** <ul><li>N3: `without_verbatim_prefix` (`build/src/lib.rs:280-289`); der übernommene Test `unc_paths` läuft hier wirklich (über `\\localhost\c$`, nicht übersprungen).</li><li>Mein zusätzlicher Test legt auch `OUT_DIR` auf den UNC-Pfad: `rc.exe` schreibt die `.res` dorthin, und das Link-Argument ist ein UNC-Pfad; das ist grün.</li><li>N5: `rc_archs` (ARM64 → `arm64`, dann `x64`), `describe` ohne verdoppelte Backslashes, getestet.</li><li>N4: Attestierung für zip und MSI vorhanden.</li></ul>**Abzüge:** <ul><li>Der echte WiX-/MSI-Lauf mit den versionierten EXEs ist weiter ungeprüft.</li><li>Die Attestierung ist bis zur Veröffentlichung des Repos ohne Wirkung.</li></ul> |
| Enterprise-Readiness | 15 % | 8.9 | **Stark:** <ul><li>N1 in der Tiefe richtig: `WM_QUERYENDSESSION` lehnt bei getippten Tasten und fertigen Bindungen schon ab, `take_close` prüft erneut, `close_requests` ein drittes Mal mit dem aktuellen Zustand.</li><li>Echter Restart Manager gegen einen eigenen Testprozess: späte Ablehnung → 351 nach 30,2 s, Prozess bleibt, Notausgang still.</li><li>`register_restart` jetzt nach dem Logging (Einstellungen `lib.rs:134`; der Daemon war schon richtig: Logging `win/mod.rs:164`, Registrierung `:190`), mit Warnung und Längenprüfung.</li><li>Dokumentierte Grenzen für Verteilungen (`MSIRMSHUTDOWN`, fremder Installer).</li></ul>**Abzüge:** <ul><li>P7v4-N1: Der Notausgang kann nach einer Ablehnung durch den UI-Thread doch noch beenden.</li><li>Der echte MSI-Lauf fehlt weiter (andere Sitzung, `SYSTEM`, Rechte nach dem Neustart).</li><li>Keine Signatur.</li></ul> |
| Migration von komorebi | 5 % | 9.0 | Unverändert. |
| Konsistenz & Feinschliff | 10 % | 9.0 | **Positiv:** <ul><li>CHANGELOG (Added/Fixed) beschreibt alle fünf Korrekturen zutreffend.</li><li>Commit-Texte nennen bewusste Entscheidungen, etwa keinen Neustart durch den Supervisor (wegen eines möglichen Wettlaufs mit dem eigenen MSI).</li><li>Die Reviewer-Tests sind übernommen (`ui/review_p7a3.rs`, `build/tests/review_p7a3.rs`), die `_bug`-Tests prüfen jetzt das richtige Verhalten.</li><li>Clippy und Formatierung sind sauber.</li></ul>**Abzüge:** <ul><li>Der App-Pfad (`installer_requests` → `Close` → nächster Frame `close_requests` mit `installer_close` → `CancelClose` und Hinweis) ist ohne Test; geprüft ist nur `SessionEnd` und `unsaved_input`. Die Semantik von eframe 0.33.3 habe ich im Quelltext nachvollzogen (siehe unten).</li></ul> |

**Rechnung:** 0.30·9.0 + 0.20·9.3 + 0.20·9.0 + 0.15·8.9 + 0.05·9.0 + 0.10·9.0
= 2.700 + 1.860 + 1.800 + 1.335 + 0.450 + 0.900 = **9.045 ≈ 9.0**

## Note und Ergebnis

**9.0 / 10 — BESTANDEN** (Schwelle 8.5).

## Status der Befunde aus Versuch 3

| Befund | Status | Beleg |
|---|---|---|
| P7v3-N1 Installer-Pfad prüft weniger als normales Schließen; Wettlauf im Frame | **behoben** (Folgepunkt P7v4-N1) | <ul><li>`ui/mod.rs:121-123` (`unsaved_input`), `hotkeys_page.rs:145-148` (`has_uncommitted_keys`, ändert nichts), `ui/mod.rs:1312` (Meldung nach jedem Frame).</li><li>`session_end.rs:123-133` (`take_close` prüft erneut), `ui/mod.rs:692-728` (`installer_requests` setzt nur `installer_close` und `Close`; `close_requests` mit `ask_before_closing`).</li><li>Tests `installer_keeps_a_key_combination_being_typed`, `installer_keeps_a_complete_new_binding`, `close_is_rechecked_on_the_ui_thread` grün; meine RM-Probe „late“ (siehe Testlauf).</li></ul> |
| P7v3-N2 Erzwungenes Herunterfahren, Teil-Schließen undokumentiert | **behoben** | `installation.md:282-293`, `settings.md:498-499`, `session_end.rs:24-26`, CHANGELOG. Kein Neustart durch den Supervisor, als Entscheidung begründet. |
| P7v3-N3 `tessera-build` auf Netzwerkpfaden | **behoben** | `build/src/lib.rs:280-289`, `:337`; `unc_paths` läuft über `\\localhost\c$`; mein Test mit `OUT_DIR` auf UNC grün. |
| P7v3-N4 Keine Attestierung | **behoben** (wirkt erst bei öffentlichem Repo) | `release.yml:198-219`, `releasing.md:79-101`, `installation.md:97-106`. Pins per GitHub-API geprüft. |
| P7v3-N5 Kleinigkeiten | **behoben** | Logging-Reihenfolge `settings/src/lib.rs:132-134`; Länge `common/src/end_session.rs:90-117` (UTF-16, mit NUL, getestet; mein Test `ok_restart_line_limit` prüft die Grenze genau); ARM64 `build/src/lib.rs:210-235`; Fehlertext `:249-273`. |

## Gefundene Probleme

### Kritisch
Keine gefunden.

### Hoch
Keine gefunden.

### Mittel
Keine gefunden.

### Niedrig

**P7v4-N1 – Der 10-s-Notausgang beendet den Prozess auch, nachdem der UI-Thread das Schließen abgelehnt hat** — BESTÄTIGT (echter Restart Manager, eigener Testprozess)
- **Fundstellen:**
  - `crates/settings/src/session_end.rs:268-276` (`exit_if_stuck`): Der Thread startet bei
    `WM_ENDSESSION` mit Zustimmung, schläft 10 s und beendet den Prozess, wenn `may_exit_now()`
    (`:143-145`) dann wahr ist.
  - `crates/settings/src/ui/mod.rs:704-719`: `close_requests` lehnt ein Installer-Schließen bei
    offenen Eingaben ab (`CancelClose`, Hinweis), sagt das aber `SessionEnd` nicht. Der
    Notausgang weiß nichts von der Ablehnung.
- **Ablauf:**
  - Der Installer fragt, nichts ist gemeldet; er erhält die Zustimmung.
  - Der UI-Thread findet im nächsten Frame noch nicht gemeldete Eingaben und bleibt offen.
  - Der Benutzer folgt dem Hinweis `INSTALLER_WAITS` und speichert innerhalb von 10 s.
  - Der Notausgang sieht jetzt einen sauberen Zustand und ruft `std::process::exit(0)`: Das
    Fenster verschwindet, ohne dass der Benutzer es schließt.
  - Speichert er erst nach 10 s, bleibt es offen. Das Verhalten hängt also vom Zeitpunkt ab.
- **Nachweis:** `review-tests/phase-7-attempt-4-rm.ps1 -Mode late-save` (Ablehnung nach
  0,6 s, Speichern nach 3,6 s): `RmShutdown` liefert 0 nach 10,2 s, der Prozess endet mit 0. Mit
  `-Mode late` (ohne Speichern): 351 nach 30,2 s, der Prozess läuft weiter. Unit-Test
  `obs_grace_exit_after_the_ui_refused`.
- **Folge:**
  - Kein Datenverlust: Es wird nur bei sauberem Zustand und ohne laufendes Speichern beendet.
    Für den Installer ist es sogar günstig, er läuft ohne „Retry“ weiter.
  - Aber `settings.md:495-496` und `strings.rs:125-126` sagen „close the window and retry in the
    installer“, und `exit` überspringt `on_exit`. Nicht gezählte Eingaben, etwa ein ungültiger
    Wert in einem Textfeld mit Fokus oder ein neuer Map-Name, gingen in diesem Moment verloren,
    wie schon beim normalen Notausgang.
- **Fix:**
  - Im Ablehnungszweig von `close_requests` den Notausgang entschärfen, z. B. mit
    `SessionEnd::cancel_close()`, das ein Flag setzt, welches `exit_if_stuck` vor `exit` prüft.
  - Oder das Verhalten bewusst dokumentieren („saving within a few seconds lets the installer
    continue“).

**P7v4-N2 – Kleinigkeiten zur Attestierung**
- **Zu starke Zusage** (`docs/installation.md:97-99`, `docs/releasing.md:82-92`):
  - Die Texte sagen, der Nachweis belege den Bau durch *den Release-Workflow* aus *dem
    getaggten Commit*.
  - `gh attestation verify <file> --repo axelcypher/windowmanager` prüft aber nur, dass die
    Attestierung aus einem Workflow dieses Repositorys stammt. Jeder Workflow mit
    `id-token: write` und `attestations: write`, etwa auf einem Branch eines Mitarbeiters, könnte
    eine erzeugen.
  - Workflow und Ref stehen zwar in der Ausgabe, geprüft werden sie nicht.
  - **Fix:** `--signer-workflow axelcypher/windowmanager/.github/workflows/release.yml` und
    `--source-ref refs/tags/v0.2.0` in die Anleitung aufnehmen, oder die Zusage auf „dieses
    Repository“ abschwächen.
- **Hülle:** Die gepinnte `actions/attest-build-provenance` ist seit v4 eine Hülle um
  `actions/attest`; ihr README empfiehlt für neue Workflows `actions/attest`
  (`release.yml:215`). Funktional gleich, kein Handlungsbedarf vor dem nächsten Dependabot-Update.

## Weitere Prüfpunkte (ohne Befund)

- **Threads:**
  - `WM_QUERYENDSESSION` und `WM_ENDSESSION` kommen auf dem Thread `session-end` an
    (`session_end.rs:178-277`), nicht auf dem UI-Thread.
  - Gemeinsam sind nur `AtomicBool` mit `SeqCst`. Nur der UI-Thread schreibt `unsaved` und
    `saving`; der Fenster-Thread schreibt `close` und `refused`.
  - Mein Stresstest `ok_query_end_and_frames_race_without_a_close_over_unsaved_state`
    (200 000 Fragen gegen wechselnde Zustände): `take_close` liefert nie `true`, während ein
    unsauberer Zustand gemeldet ist.
- **eframe 0.33.3, im Quelltext nachvollzogen:**
  - `send_viewport_cmd(Close)` fordert ein Neuzeichnen an (`egui/src/context.rs:3853`).
    egui-winit macht daraus `ViewportEvent::Close` (`egui-winit/src/lib.rs:1398-1400`).
  - Im nächsten Frame ist `close_requested()` wahr. eframe schließt nur, wenn die Ausgabe dieses
    Frames kein `CancelClose` enthält (`eframe/src/native/epi_integration.rs:269-293`).
  - Die Ablehnung in `close_requests` greift also rechtzeitig. Auch ein minimiertes Fenster
    durchläuft Frames (`glow_integration.rs:746-750`).
- **Restlücke innerhalb eines Frames:** Eingaben im selben Frame wie das Schließ-Ereignis werden
  erst von den Widgets nach `close_requests` verarbeitet. Das gilt genauso für das normale
  Schließen durch den Benutzer (Alt+F4); praktisch ohne Bedeutung.
- **Folgen von `has_uncommitted_keys`:**
  - Die Prüfung entspricht `commit_typed_keys`: eine ungültige getippte Kombination zählt, eine
    unvollständige oder schon belegte neue Bindung nicht.
  - Eine gültige Bindungszeile, deren `add_binding` dennoch scheitert (z. B. wenn die Tabelle
    nach einem Neuladen gesperrt ist und die Zeile nicht mehr angezeigt wird), hielte das Fenster
    für Installer offen, bis der Benutzer „Close without saving“ wählt. Das ist ein konstruierter
    Fall ohne Hänger.
- **Kein dauerhafter Hänger:**
  - Der Notausgang ist ein einmaliger Thread je Zustimmung.
  - Der Fenster-Thread blockiert nie.
  - Bei Ablehnung gibt der Restart Manager nach 30 s auf; bei erzwungenem Herunterfahren endet
    der Prozess nach etwa 30 s (Versuch 3).
- **`register_restart`:**
  - Die Längenprüfung zählt UTF-16-Einheiten einschließlich NUL. Genau 1023 Einheiten passen,
    1024 nicht (mein Test).
  - Der `cfg(not(windows))`-Zweig ist sauber entfallen, weil `args` jetzt immer benutzt wird.

## Testlauf

- **Arbeitskopie:** `git reset --hard dev` → `d247904`.
- **Statische Prüfungen:**
  - `cargo +1.97.0 fmt --all -- --check`: sauber.
  - `cargo +1.97.0 clippy -p tessera-common -p tessera-settings -p tessera-cli -p tessera-build --all-targets --locked -- -D warnings`:
    sauber, auch mit meinen vorübergehend eingehängten Tests.
  - `x86_64-pc-windows-gnu` ist nicht installiert, daher nicht geprüft.
- **Tests:** `cargo +1.97.0 test -p tessera-common -p tessera-cli -p tessera-build -p tessera-settings --locked`,
  alles grün. Darunter:
  - `tessera-build` 10 Unit-Tests und `review_p7a3` 2, mit `unc_paths` wirklich über
    `\\localhost\c$`;
  - `tessera-settings` 198 Unit-Tests, darunter `ui::review_p7a3`; `rm_probe` ist ignoriert;
  - `tessera-common` 33, darunter `restart_lines_are_checked_against_the_limit`.
- **Eigene Tests** (vorübergehend eingehängt, danach entfernt):
  - `review-tests/phase-7-attempt-4-settings.rs` als `crates/settings/tests/review_p7a4.rs`,
    3 grün, 1 ignoriert (Probe):
    - `obs_grace_exit_after_the_ui_refused` (P7v4-N1);
    - `ok_query_end_and_frames_race_without_a_close_over_unsaved_state`;
    - `ok_restart_line_limit`.
  - `review-tests/phase-7-attempt-4-build.rs` als `crates/build/tests/review_p7a4.rs`: grün.
    Crate und `OUT_DIR` liegen dabei auf `\\localhost\c$\…`.
- **Restart-Manager-Probe** (`review-tests/phase-7-attempt-4-rm.ps1`, nur gegen den eigenen
  Testprozess, `RmShutdown` ohne Zwang erst nach `RmGetList` mit genau diesem Prozess):

  | Fall | `RmShutdown` | Beobachtung |
  |---|---|---|
  | `late`: Zustimmung, dann Ablehnung durch den „UI-Thread“ | 351 nach 30,2 s | Der Prozess läuft weiter, der Notausgang feuert nicht. |
  | `late-save`: wie oben, Speichern nach 3,6 s | 0 nach 10,2 s | Der Notausgang beendet den Prozess mit 0 (P7v4-N1). |

- **Workflow:**
  - `actionlint` 1.7.12: Windows-Archiv gegen `actionlint_1.7.12_checksums.txt` geprüft
    (SHA-256 `6e7241b5…`); keine Befunde; danach gelöscht.
  - Per GitHub-API (nur lesend): Tag `v4.2.2` von `actions/attest-build-provenance` →
    `4d101475d8b20a2381f78447822ac1eab6504dd8`, `action.yml` dieser Version gelesen.
  - `axelcypher/windowmanager` ist `private: true`.
- **Nicht ausgeführt** (Vorgaben):
  - kein MSI, kein Start der Tessera-Programme (auch keiner selbst gebauten
    Einstellungsanwendung), keine Nachrichten an laufende Tessera-Fenster, kein Restart Manager
    gegen echte Tessera-Prozesse;
  - kein Release-Lauf: Die Attestierung ist nur statisch geprüft.

## Nur mit echtem MSI- oder CI-Lauf prüfbar

1. **Upgrade per MSI bei laufendem Tessera**, mit der echten Einstellungsanwendung:
   - Volle Oberfläche und `/qn`.
   - Offene Einstellungen ohne Eingaben, mit ungespeicherter Änderung und mit getippter, nicht
     bestätigter Tastenkombination: Erscheint „Retry“, und sieht man `INSTALLER_WAITS`?
   - Dazu der Fall von P7v4-N1: speichern innerhalb weniger Sekunden.
2. **Rechte nach dem Neustart** durch Windows bei erhöht laufendem MSI; zwei angemeldete
   Benutzer; Installation als `SYSTEM`.
3. **Dateiversionsregeln** bei zwei MSIs mit gleicher Dateiversion (aus Versuch 3).
4. **Attestierung:** erst nach Veröffentlichung des Repositorys. Den ersten Release-Lauf auf den
   grünen Job `attest` prüfen, dann
   `gh attestation verify <msi> --repo axelcypher/windowmanager --signer-workflow axelcypher/windowmanager/.github/workflows/release.yml`.
5. **CI:** Tag-auf-`main`-Prüfung im echten Release-Lauf, Required Checks für PRs auf `main`.

## Was für eine höhere Note nötig wäre

1. **P7v4-N1:** den Notausgang bei einer Ablehnung durch den UI-Thread entschärfen und den
   App-Pfad (`installer_requests` → `close_requests`) testen.
2. **P7v4-N2:** die Prüfanleitung um `--signer-workflow` (und `--source-ref`) ergänzen.
3. **Upgrade:** den echten MSI-Lauf durchführen und die Doku vom Vorbehalt befreien.

## Begründung der Note

- **Wie die Note zustande kam:** Je Kriterium wurde die Umsetzung gegen die verbleibenden
  Punkte abgewogen und gewichtet gemittelt (9.045).
- **Warum höher als Versuch 3:**
  - Alle fünf Befunde sind behoben. Beim Kern (N1) ist die Prüfung jetzt dreistufig und mit dem
    echten Restart Manager belegt.
  - Die Attestierung ist sauber: Rechte nur im Job, richtige Bedingung, Pins verifiziert.
  - Der Build auf Netzwerkpfaden ist nachweislich repariert, auch mit Ausgabe auf dem Share.
- **Warum nicht höher:**
  - Der Notausgang wirkt nach einer Ablehnung durch den UI-Thread noch, je nach Zeitpunkt (N1).
  - Die Prüfanleitung verspricht mehr, als der Befehl prüft (N2).
  - Der App-Pfad ist ungetestet, und der echte MSI-Lauf steht weiter aus.
- **Ergebnis:** Kein Befund ist mittel oder höher. 9.0 liegt über der Schwelle von 8.5, also
  **BESTANDEN**.

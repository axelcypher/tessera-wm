# Review Phase 8 – Community-Regeln (Versuch 1)
**Note: 8.0 / 10** — NICHT BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird der automatische, regelmäßige Import von komorebis Community-Datei `applications.json`
(LGUG2Z/komorebi-application-specific-configuration, MIT). Der Wunsch des Auftraggebers lautet:
„Die Community-Datei soll automatisch und regelmäßig importiert werden.“ Die Änderung besteht aus
zwei Commits:
- `beb0e59`: die Basisschicht im Kern (`RuleSet::compile_layered`, `WindowManager::set_community_rules`);
- `af893c0`: Konfiguration, Updater-Thread mit WinHTTP, Cache, IPC, CLI, Einstellungsanwendung,
  Doku und Schema.

Zusammen sind das 46 Dateien mit +3 122/−24 Zeilen.

Was gut ist:
- **Der Wunsch ist erfüllt.** Die Funktion ist standardmäßig an und prüft alle 24 h. Die Anfragen
  sind bedingt (`If-None-Match`/`If-Modified-Since`). Es gibt einen Cache der letzten guten
  Version, `exclude`, eine Policy-Sperre, `tesserac rules community|update` und einen Abschnitt auf
  der Seite *App rules*.
- **Die echte Datei läuft fehlerfrei durch.** Sie hat 63 KB, 226 Anwendungen und 368 Regeln. Alle
  368 Regeln werden übernommen, keine wird übersprungen.
- **Die Vorrangregeln stimmen mit der Doku überein.** Das bestätigt mein Orakel-Property-Test mit
  2 000 Fällen, auch für inkrementell angehängte Laufzeitregeln.
- **Der Zeitplan ist eine reine Funktion,** und die Lebensdauer der WinHTTP-Handles ist sauber.
- **Das Beenden mit laufender Anfrage blockiert nicht.**
- **Leerlauf:** Der Thread schaut alle 15 min auf die Uhr, sonst passiert nichts.

Durchgefallen ist der Versuch an zwei Befunden:
- **P8-H1 (Hoch):** Eine heruntergeladene Datei kann den Manager-Thread minutenlang blockieren und
  den Daemon in den Speicherüberlauf treiben, dauerhaft über den Cache. Eine solche Datei kann
  bösartig, kaputt oder von einem feindlichen Mirror sein. Gemessen (Release): 300
  Regex-Bedingungen nahe der Größengrenze (27 KB) kosten 3.8 s Manager-Thread und +342 MiB.
  Erlaubt sind 10 000 solcher Regeln in < 1 MB, also hochgerechnet ≈ 128 s und ≈ 11 GB.
- **P8-M1 (Mittel):** Bestehende Benutzerregeln, die eine Anwendung nur *platzieren* (Workspace,
  Monitor, Slot), werden durch ein `ignore` der Community still wirkungslos. Die echte Datei
  ignoriert 63 Programme komplett, z. B. `Zoom.exe`, `paintdotnet.exe`, `Dropbox.exe` und
  `SnippingTool.exe`.

Dazu kommen fünf niedrige Befunde (P8-N1 bis P8-N5).

Ohne Befund sind:
- `cargo clippy --workspace --all-targets -- -D warnings`;
- clippy für `x86_64-pc-windows-gnu` (Daemon, Settings, CLI, alle Targets);
- `cargo fmt --check`;
- 688 Tests der sechs Crates (0 fehlgeschlagen);
- die Simulations-Property-Tests des Daemons mit 1 500 Fällen.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 7.0 | Die Kernlogik ist korrekt. Geprüft habe ich die Vorrangregeln der Schichten (Orakel, 2 000 Fälle), Backoff und Zeitplan (Property-Test „keine heiße Schleife, Verzögerung ≤ Intervall“) und Cache-Semantik (letzte gute Version, fremde URL, 0 bzw. > 10 000 Regeln). Ebenso korrekt: atomares Schreiben, Start ohne Netz und ohne Cache, Policy, Reload und Panic-Neustart (Code) sowie das Beenden während einer Anfrage (Test). Der `unsafe`-Code in `win/http.rs` ist korrekt, und jeder Block hat einen SAFETY-Kommentar. Abzug: P8-H1, denn eine Eingabe aus dem Netz kann den Kern des Programms dauerhaft lahmlegen, bei standardmäßig eingeschalteter Funktion. Weiterer Abzug für P8-M1 (stille Verhaltensänderung bestehender Konfigurationen) und für die Randfälle P8-N1 und P8-N3. |
| Feature-Vollständigkeit | 20 % | 9.2 | Der Wunsch ist vollständig umgesetzt: automatisch, regelmäßig, bedingt, mit Cache, Status, manuellem Update, Ausschlüssen, Policy-Sperre, eigener URL (Mirror), CLI und UI. Kleine Abzüge: Bereits verwaltete Fenster folgen einer neuen Version nicht (P8-N1). Dass Benutzerregeln überschattet werden, sieht man nirgends (P8-M1). |
| Testqualität & Abdeckung | 15 % | 8.0 | Gut sind 21 neue Unit-Tests: `Updater` mit Fake-HTTP, Zeitplan, Backoff, fremde URL, kaputter Cache, Konvertierung, Ausschluss, Statusformat, UI-Render-Test in vier Zuständen und Statuszeile. Dazu kommen drei Manager-Tests (Basisschicht, Reload, Policy) und drei Kern-Tests. Lücken: Die Thread-Schleife (`spawn`, `CheckNow`, `Configure`, `publish`) und der Panic-Neustart mit Community-Schicht sind ungetestet. Es gibt keine Tests mit feindlicher Eingabe (P8-H1 wäre aufgefallen) und keinen Property-Test der Schichtsemantik. `win/http.rs` ist ganz ungetestet: kein Windows-Integrationstest für Header, 304 und Größenlimit. Der Policy-Test des Daemons setzt `locked_keys` von Hand. |
| Performance / geringe Last | 10 % | 8.0 | Im Leerlauf ist die Last vorbildlich: alle 15 min ein Aufwachen, eine bedingte Anfrage pro Tag, 304 ohne Body. Die echte Datei kostet auf dem Manager-Thread 7.5 ms für die Konvertierung und 5.9 ms für das Kompilieren (Release), die Auswertung 3.8 µs je Fenster. Abzug: Konvertierung und Kompilieren laufen auf dem Manager-Thread und nicht im Updater. Die ganze Schicht wird bei jedem Reload und jedem `clear-*-rules` neu kompiliert. Es gibt keine Budgets: Die Kosten skalieren ungebremst mit der Datei (P8-H1). |
| Codequalität | 10 % | 8.5 | Die Struktur ist klar: `Http`-Trait, reine `next_check`/`retry_delay`, `Updater` ohne Ein- und Ausgabe außer dem Cache, kleiner WinHTTP-Wrapper mit RAII-Handles in der richtigen Drop-Reihenfolge. Der Code ist gut dokumentiert, clippy ist auf beiden Targets sauber. Abzug: Jede Version wird dreimal konvertiert bzw. kompiliert (Updater, `rules_from`, `compile_layered`). Kommentare behaupten die „Reihenfolge der Datei“ (P8-N4). Die Thread-Schleife hat keine Panic-Absicherung (P8-N3). |
| Dokumentation | 10 % | 8.4 | Gründlich: Abschnitt `[community_rules]` mit Vorrang, Updates, Policy, ausgehendem HTTPS und Cache, dazu `daemon.md` (Netzwerk, Dateien), `ipc.md`, `settings.md`, `migration.md`, CHANGELOG mit Hinweis auf die standardmäßige Netzwerkanfrage, Vorlage in `tessera.toml`. Ungenau: „never delays window management“ stimmt nicht (P8-H1, P8-N4). „What the file can do“ verschweigt die Ressourcenfrage. Die „order of the file“ ist alphabetisch. Dass Platzierungsregeln überschattet werden können (P8-M1), steht nur indirekt da („for every attribute they set“). |

Gewichtet: 0.35·7.0 + 0.20·9.2 + 0.15·8.0 + 0.10·8.0 + 0.10·8.5 + 0.10·8.4 = 2.450 + 1.840 + 1.200 + 0.800 + 0.850 + 0.840 = **7.98 ≈ 8.0**

## Prüfung der Projektangaben
| Angabe | Ergebnis | Beleg |
|---|---|---|
| WinHTTP mit System-Proxy, nur HTTPS, 4 MiB, 30 s | **stimmt**. `WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY` gibt es ab Windows 8.1. Die Weiterleitung von HTTPS nach HTTP verbietet die Standard-Policy von WinHTTP. Die 30 s gelten **je Schritt**, eine Gesamtfrist gibt es nicht (P8-N3). | `crates/daemon/src/win/http.rs:23`, `70-81`, `107`, `133-139`, `211-235`; `crates/config/src/community.rs:83-113` |
| Download im eigenen Thread, nie im Manager-Thread | **stimmt für den Download**. Konvertierung und Kompilieren laufen aber im Manager-Thread, beim Start ebenso (P8-H1). | `crates/daemon/src/community.rs:408`; `manager.rs:223`, `260`, `740`, `1390` |
| Bedingte Anfragen (ETag/Last-Modified) | **stimmt** | `win/http.rs:112-120`; `community.rs:303-321` |
| Backoff 2 min, verdoppelnd, ≤ 6 h, ≤ Intervall; reiner Zeitplan | **stimmt**. Mein Property-Test findet keine heiße Schleife. Kleinigkeit: Fehlschläge manueller Prüfungen zählen beim nächsten regulären Backoff mit (P8-N3). | `community.rs:122-162`, `281` |
| Cache atomar; letzte gute Version bleibt; 0 oder > 10 000 Regeln abgelehnt; Cache fremder URL ignoriert | **stimmt**. Die 10 000 zählen Regeln, nicht Bedingungen und nicht Regex-Größe (P8-H1). | `config/src/community.rs:237-272`; `daemon/src/community.rs:216-218`, `331-358`; `store.rs:47-62` |
| `compile_layered`: Benutzer-, Maschinen- und Policy-Regeln schlagen die Community, auch eine Aktion ein `ignore` | **stimmt für Aktionen** (Orakel-Test). Regeln **ohne Aktion** (nur Platzierung) verlieren gegen ein Community-`ignore` (P8-M1). | `crates/core/src/rules.rs:529-538`, `604-640` |
| Optionen und `transparency = false` bleiben, `exclude` lässt Einträge weg | **stimmt**; per Name oder per `exe` (auch bei Legacy-Exe-Regeln, die zu `Equals` werden) | `config/src/community.rs:216-232`; Test `ok_precedence_matrix` |
| Laufzeitregeln oben; Schicht übersteht Reload und Panic-Neustart | **stimmt** (Code gelesen, Reload getestet; Panic-Neustart ungetestet) | `wm/mod.rs:206-217`, `508`; `wm/commands.rs:641`; `manager.rs:1720` |
| IPC `community-rules`/`update-community-rules`; CLI mit 150 s Polling | **stimmt** | `manager.rs:1103-1110`, `1412-1451`; `cli/src/main.rs:391-446` |
| Einstellungen: Status, Update now, durchsuchbare Liste, Ausschluss über ⋯ | **stimmt**, unter Xvfb gesichtet. Einschränkungen siehe P8-N2. | `settings/src/ui/rules_page.rs:44-233` |
| `enabled = false` in `policy.toml` schaltet ab und sperrt | **stimmt**. Der Thread startet trotzdem, bleibt aber untätig (kein Netzwerk). `rules update` wird abgelehnt. | `config/src/load.rs` (Test `policy_can_disable_the_community_rules`); `manager.rs:1404-1410`, `1439-1451` |

## Ausgeführte Prüfungen
- **Basis:** Worktree auf `af893c0` (fast-forward von `claude/windows-window-manager-multimonitor-c4z0gh`).
- **Lints:**
  - `cargo clippy --workspace --all-targets -- -D warnings` → Exit 0;
  - `cargo clippy -p tessera-daemon -p tessera-settings -p tessera-cli --all-targets --target x86_64-pc-windows-gnu -- -D warnings` → Exit 0;
  - `cargo fmt --all -- --check` → sauber.
- **Tests:** `cargo test -p tessera-core -p tessera-config -p tessera-daemon -p tessera-cli -p tessera-ipc -p tessera-settings` → **688 passed**, 0 failed, 6 ignored.
- **Property-Tests:** `PROPTEST_CASES=1500 cargo test -p tessera-daemon --lib random_desktop_sessions` → 2 passed. Die Simulation läuft ohne Community-Schicht. Bei `base_len = 0` ist die neue Auswertung äquivalent zur alten; das deckt mein Orakel-Test ab.
- **Echte Datei:** `git clone --depth 1` des Community-Repos (Stand 15.10.2026). Ergebnis:
  - 226 Anwendungen, 368 Regeln, 0 übersprungen;
  - Kategorien: 168 `ignore`, 122 `tray_and_multi_window`, 24 `object_name_change`, 23 `floating`, 16 `manage`, 10 `layered`, 4 `slow_application`, 1 `transparency_ignore`;
  - 61 Titel-Bedingungen. Damit ist `has_title_conditions` für alle Benutzer an, und jeder Titelwechsel eines verwalteten Fensters wertet alle Regeln aus. Bei 3.8 µs je Auswertung ist das unkritisch.
- **Eigene Tests:** `review-tests/phase-8-attempt-1.rs`, für den Lauf temporär als `crates/daemon/tests/review_p8a1.rs` eingebunden (nur öffentliche API, keine neuen Abhängigkeiten). **10 Tests:**
  - 6 `ok_*` bestehen:
    - Vorrang-Matrix;
    - Orakel-Property-Test der Schichten (2 000 Fälle, auch mit `evaluate_from`);
    - Müll-Eingaben, darunter 10 000 verschachtelte `[` und eine Regex über der Grenze;
    - Beenden während einer Anfrage (der Drop blockiert nicht, der Thread endet, der Cache ist geschrieben);
    - Zeitplan-Property-Test (64 Folgen aus 200/304/500/kaputt/Timeout mit Uhrsprüngen: nach jeder Prüfung liegt die nächste in der Zukunft, ≤ Intervall);
    - Standard-URL.
  - 2 `bug_*` schlagen erwartungsgemäß fehl (P8-H1, P8-M1).
  - 2 `measure_*` geben Messwerte aus: die echte Datei und eine Regel mit 40 000 Bedingungen.
  - clippy `-D warnings` und rustfmt sind für die Datei sauber.
- **Messungen (Release, `--test-threads 1`):**
  - Echte Datei: Konvertierung 7.5 ms, Kompilieren 5.9 ms, Auswertung 3.8 µs je Fenster.
  - `\w{20}` ist die längste Wiederholung, die unter der Regex-Grenze von 1 MiB noch kompiliert (case-insensitive, Unicode). 300 solche Titel-Regeln (26 890 Byte, 89 Byte je Regel) ergeben:
    - 1.93 s Konvertierung und 1.91 s Kompilieren;
    - +342 MiB RSS;
    - 97 ms für die erste Auswertung eines Fensters.
  - Eine Regel mit 40 000 `DoesNotContain`-Bedingungen (2.9 MB) kostet 0.27 ms je Auswertung.
- **Einstellungsanwendung unter Xvfb (eigenes Display `:87`):**
  - Aufbau: `--page rules` mit einem Cache aus der echten Datei und `exclude = ["Zoom"]`.
  - Liste, Suche („zoom“) und Durchstreichen funktionieren.
  - Der Pfeil zwischen Bedingung und Wirkung erscheint als leeres Kästchen, die Spalten sind schmal (P8-N2).
- **Code gelesen:** Kern, Konfiguration, Daemon, WinHTTP, Manager, CLI, Settings, Doku. Die Windows-Teile habe ich nur gelesen und für Windows mit clippy geprüft.
- **Aufräumen:** Der Produktcode ist unverändert, die temporäre Testdatei entfernt. Mein Xvfb und die Einstellungsanwendung sind beendet, das Target-Verzeichnis ist gelöscht.

## Stärken
- **Durchdachte Trennung:** Netzwerk im eigenen Thread hinter einem Trait, reiner Zeitplan, `Updater` ohne Ein- und Ausgabe außer dem Cache. Dadurch sind fast alle Fälle ohne Netz testbar.
- **Robuster Cache:**
  - Die Datei wird vor dem Speichern validiert.
  - Sie wird atomar geschrieben, mit fsync.
  - Ein Cache einer anderen URL zählt nicht; ein kaputter Cache führt zu einem neuen Download.
  - Ein 304 ohne Cache ist ein Fehler, und ein unveränderter Body zählt als „unverändert“.
- **Sparsam:** Bedingte Anfragen, die Sitzung wird wiederverwendet, 15-min-Takt nur gegen Ruhezustand und Uhrsprünge. Bei identischen Regeln ändert sich nichts (`diff`).
- **Klare Vorrangsemantik:** `ignore` gewinnt innerhalb einer Schicht, die Aktion der oberen Schicht gewinnt über die Schichten. Das ist dokumentiert und mit `evaluate_from` konsistent.
- **Gute Bedienbarkeit:** Statuszeile, „Update now“ mit Spinner und Ergebnis, Suche über Name, Bedingung und Wirkung, Ausschluss per Menü mit Policy-Sperre. `tesserac rules community` zeigt alles inklusive des letzten Fehlers.
- **Transparenz:** CHANGELOG und Doku nennen die standardmäßige ausgehende Anfrage und wie man sie per Policy abschaltet.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch

**P8-H1 – Eine heruntergeladene Datei kann den Manager-Thread blockieren und den Speicher sprengen, dauerhaft über den Cache**
- Fundstelle:
  - `crates/core/src/rules.rs:720`: Grenze von 1 MiB **je Regex**, ohne Gesamtbudget und ohne `dfa_size_limit`.
  - `crates/config/src/community.rs:247`: `MAX_RULES` zählt Regeln, nicht Bedingungen oder Regex-Größe.
  - `crates/config/src/migrate/rules.rs:123`: jede Regel wird bei der Konvertierung kompiliert.
  - `crates/daemon/src/community.rs:472`: `rules_from` konvertiert im Manager-Thread.
  - `crates/core/src/wm/mod.rs:537`: `set_community_rules` kompiliert erneut.
  - `crates/daemon/src/manager.rs:223`, `260`: dasselbe beim Start aus dem Cache.
  - `wm/mod.rs:508` und `wm/commands.rs:641`: Neukompilieren bei jedem Reload und jedem `clear-*-rules`.
- **BESTÄTIGT** (`bug_regex_heavy_file_is_bounded`, Release). 300 Titel-Regeln `\w{20}` (27 KB) kosten 3.8 s im Manager-Thread und +342 MiB, die erste Auswertung eines Fensters 97 ms.
- Eine Datei mit 10 000 solchen Regeln hat ≈ 0.9 MB, liegt also unter beiden Grenzen. Sie besteht die Validierung im Updater, weil dieser die Regeln einzeln kompiliert und wieder freigibt (≈ 64 s), und wird gecacht. Hochgerechnet folgt dann:
  - ≈ 128 s Blockade des Manager-Threads und ≈ 11 GB Speicher, also Absturz durch Speichermangel;
  - danach eine Blockade oder ein Absturz bei **jedem Start**, weil `Manager::new` den Cache vor dem ersten Fenster anwendet;
  - und ≈ 3 s je Fensterauswertung, also bei jedem Titelwechsel.
- Rust-Regex hat keinen katastrophalen Backtracking-Fall (kein ReDoS im klassischen Sinn). Der Angriffsvektor sind Kompilierzeit, Speicher und Lazy-DFA.
- Hoch, weil drei Umstände zusammenkommen:
  - Die Eingabe kommt aus dem Netz, aus einem Drittanbieter-Repository mit Community-PRs, von einem konfigurierbaren Mirror oder hinter einer TLS-Inspektion.
  - Die Funktion ist standardmäßig für alle Benutzer an.
  - Die Folge, ein lahmgelegter Fenstermanager, besteht über Neustarts hinweg, bis der Benutzer den Cache löscht oder die Funktion abschaltet.
- Die Doku verspricht das Gegenteil: „never delays window management“ (`docs/configuration.md:684`). „What the file can do“ (`:672-675`) nennt keine Ressourcengrenzen.
- Fix:
  1. Ein Budget für die Community-Schicht, geprüft im Updater **und** beim Laden des Caches; überschreitet die Datei es, wird sie abgelehnt und die letzte gute Version bleibt. Mögliche Grenzen:
     - kleine `size_limit`/`dfa_size_limit` je Regex, z. B. 64 KiB;
     - höchstens einige Hundert Regex-Bedingungen;
     - eine Obergrenze für Bedingungen insgesamt und je Regel, z. B. 20 000 und 64.
  2. Die Schicht einmal außerhalb des Manager-Threads konvertieren und kompilieren. Der Manager bekommt die fertige Schicht (z. B. `Arc<[CompiledRule]>`), und `compile_layered` übernimmt sie bei Reload und Laufzeitregeln, statt neu zu kompilieren.
  3. `bug_regex_heavy_file_is_bounded` in die Suite übernehmen.

### Mittel

**P8-M1 – Platzierungsregeln ohne Aktion werden von einem Community-`ignore` still überschattet**
- Fundstelle: `crates/core/src/rules.rs:629-639`. Nur eine *Aktion* (oder `geometry`/`sticky`) der oberen Schicht ersetzt das `ignore` der Basisschicht. Beschrieben ist das in `docs/configuration.md:653-657`.
- **BESTÄTIGT** (`bug_placement_rule_is_shadowed_by_a_community_ignore`). Eine Regel `exe = "Zoom.exe"`, `workspace = "chat"` verwaltet und platziert Zoom ohne Community-Schicht. Mit der Schicht wird Zoom ignoriert, weil die echte Datei `Zoom.exe` komplett ignoriert.
- Die echte Datei ignoriert 63 Programme vollständig über `exe`, darunter `paintdotnet.exe`, `Dropbox.exe`, `1Password.exe`, `SnippingTool.exe`, `copyq.exe` und `ProcessHacker.exe`.
- Bestehende Konfigurationen ändern damit nach dem Update ihr Verhalten, ohne Log, Warnung oder Hinweis in UI und CLI. Die Funktion ist standardmäßig an, und eine spätere Community-Version kann jederzeit weitere Programme hinzufügen.
- Formal entspricht das der Doku („for every attribute they set“). Es widerspricht aber dem Versprechen „your rules always win“ in UI, README und CHANGELOG, und die Ursache ist für Benutzer kaum zu finden.
- Fix (eines davon):
  - (a) Eine passende konfigurierte Regel mit Platzierung (`workspace`, `monitor`, `slot`, `follow`) hebt ein Community-`ignore` auf, wie eine Aktion `manage`.
  - (b) Überschattete Regeln erkennen und melden: Warnung im Log nach Laden oder Download, Zeile in `tesserac rules community`, Hinweis an der Regel in der Einstellungsanwendung. Dazu ein Satz im CHANGELOG zur Verhaltensänderung.

### Niedrig

**P8-N1 – Bereits verwaltete Fenster folgen einer neuen Community-Version nicht**
- Fundstelle: `crates/core/src/wm/mod.rs:536-545`. `set_community_rules` setzt nur `m.rule` neu und klassifiziert nicht.
- Beim ersten Start ohne Cache kommt der Download 15 s nach dem Start (`STARTUP_DELAY_SECS`, `daemon/src/community.rs:42`). Fenster, die die Community ignoriert oder schweben lässt, sind dann schon gekachelt und bleiben es, bis sie geschlossen werden (z. B. PowerToys, 1Password, Rechner).
- Umgekehrt werden Fenster, deren `ignore` per `exclude` wegfällt, erst bei einem Titelwechsel oder einer Wiederanzeige verwaltet.
- Die Doku („evaluated again, as after a change of `[[rules]]`“) ist formal richtig, lässt aber anderes erwarten.
- Fix: Verwaltete Fenster, deren Ergebnis neu `ignore` oder `float` ist, beim Anwenden einer neuen Schicht freigeben bzw. schweben lassen (mindestens bei der ersten Schicht nach dem Start). Andernfalls das Verhalten in der Doku ausdrücklich nennen.

**P8-N2 – Kleinere Mängel der Oberfläche**
- Fundstelle: `crates/settings/src/ui/rules_page.rs:189`, `170-171`; `crates/settings/src/ui/mod.rs:264`, `402`, `895`.
- Unter Xvfb gesichtet:
  - Das `→` zwischen Bedingung und Wirkung fehlt in der Monospace-Schrift und erscheint als leeres Kästchen („`exe = "1Password.exe" □ ignore`“).
  - Die Spalten des Grids sind sehr schmal: Namen brechen mitten im Wort um („1Passwo / rd“, „Adobe Photosh / op“), obwohl das Fenster 1 400 px breit ist. Die Liste ist auf 320 px Höhe begrenzt.
- Der Status wird nur beim Betreten der Seite, beim Start des Daemons und während einer Prüfung abgefragt:
  - Nach dem Speichern von `enabled = true` bleiben „Switched off.“ und ein gesperrtes „Update now“ stehen, bis man die Seite neu betritt.
  - Die Zahlen nach einer Änderung von `exclude` bleiben ebenso alt.
- Die Liste zeigt den Cache auch dann, wenn er von einer anderen `url` stammt.
- Fix: ASCII `->` oder eine proportionale Schrift für den Pfeil, Spaltenbreiten setzen, den Status nach dem Speichern neu abfragen, die Herkunft der Liste prüfen.

**P8-N3 – Randfälle des Updater-Threads**
- Fundstelle: `crates/daemon/src/win/http.rs:23`, `122`, `124`, `211-235`; `crates/daemon/src/community.rs:281`, `408-461`; `crates/daemon/src/store.rs:221-226`.
- **Keine Gesamtfrist:** Die 30 s gelten je Schritt. Ein Server, der tröpfchenweise sendet, hält den Thread beliebig lange. CLI und UI geben nach 150 s auf; die Fensterverwaltung ist nicht betroffen.
- **Kein Panic-Schutz:** Endet der Thread durch einen Panic, merkt das niemand. Nach „Update now“ bleibt `checking` dann für immer `true`: Der Spinner dreht weiter, und `rules update` wartet 150 s.
- **Backoff:** Fehlgeschlagene *manuelle* Prüfungen erhöhen `failures`. Die nächste reguläre Prüfung wartet nach einem Fehlschlag dann z. B. 4 statt 2 min (trivial).
- **VERMUTET:** WinHTTP-Fehlercodes (`0x80072EE2` u. ä.) erscheinen wahrscheinlich ohne Text, weil `FormatMessage` aus dem System die WinHTTP-Meldungen nicht kennt. In `last error` stünde dann nur der Code.
- **VERMUTET, selten:** Endet der Prozess während des durablen Schreibens (der Thread wird nicht gejoint), bleibt `community-rules.json.<pid>-<n>.tmp` (bis 4 MiB) liegen.
- Fix:
  - eine Gesamtfrist je Anfrage (z. B. 120 s, geprüft in `read_body`);
  - `catch_unwind` um `check` mit Fehlerstatus;
  - Fehlschläge manueller Prüfungen nicht für den Backoff zählen;
  - WinHTTP-Meldungen mit `FORMAT_MESSAGE_FROM_HMODULE` (`winhttp.dll`) auflösen oder eigene Texte für die häufigen Codes verwenden;
  - verwaiste `.tmp`-Dateien beim Start löschen.

**P8-N4 – Ungenauigkeiten in Doku und Kommentaren**
- Fundstelle:
  - `docs/configuration.md:684`, `672-675`;
  - `crates/config/src/community.rs:183`, `185`, `254`;
  - `crates/settings/src/community.rs:41`;
  - `docs/ipc.md:89`;
  - `crates/core/src/wm/mod.rs:1146`.
- „never delays window management“ stimmt nicht (siehe P8-H1). Konvertierung und Kompilieren laufen im Manager-Thread, beim Start und bei jedem Reload.
- „in the order of the file“: `serde_json` ist ohne `preserve_order` gebaut (`Cargo.lock`, kein `indexmap`), die Einträge sind also **alphabetisch** sortiert. Der Test `converts_entries_in_file_order` verwendet ohnehin sortierte Namen und kann das nicht bemerken. Die echte Datei ist sortiert, praktisch hat das keine Folgen.
- `ipc.md` nennt den Fehler „the community rules updater is not running“ nicht.
- Die Regel-Indizes im Debug-Log (`rules = ?outcome.matched`) sind jetzt um die Länge der Community-Schicht verschoben.
- Fix: Texte korrigieren und die Debug-Ausgabe nach Schicht trennen.

**P8-N5 – Testlücken**
- Fundstelle: `crates/daemon/src/community/tests.rs`, `crates/daemon/src/manager/tests.rs`, `crates/daemon/src/win/http.rs`.
- Ungetestet sind:
  - die Thread-Schleife (`spawn`, `CheckNow`, `Configure`, `publish`, Ende beim Drop); mein `ok_shutdown_with_a_request_in_flight` deckt einen Teil ab;
  - der Panic-Neustart mit Community-Schicht (`manager.rs:1720`);
  - feindliche Dateien;
  - die Schichtsemantik als Property-Test (mein `ok_layered_actions_follow_the_oracle`);
  - der WinHTTP-Client unter Windows: Header-Abfrage, 304, Größenlimit über `Content-Length` und ohne, Weiterleitung.
- Der Policy-Test des Daemons setzt `locked_keys` von Hand, statt `policy.toml` zu laden.
- Fix: meine `ok_*`-Tests übernehmen, einen Windows-CI-Test mit einem lokalen HTTPS-Server (selbstsigniertes Zertifikat im Testspeicher) oder wenigstens gegen die echte URL ergänzen, und einen Manager-Test für Panic und Neustart mit Cache.

## Priorisierte Fix-Liste
1. **P8-H1:**
   - ein Budget für die Community-Schicht (Regex-Größe je Bedingung, Zahl der Regex-Bedingungen, Bedingungen insgesamt und je Regel), geprüft im Updater und beim Laden des Caches;
   - Konvertieren und Kompilieren einmal außerhalb des Manager-Threads, die kompilierte Schicht bei Reload und Laufzeitregeln wiederverwenden;
   - den Test übernehmen und die Doku korrigieren.
2. **P8-M1:** Platzierungsregeln heben ein Community-`ignore` auf, oder überschattete Regeln werden in Log, CLI und UI gemeldet; Hinweis im CHANGELOG.
3. **P8-N1:** Beim Anwenden einer neuen Schicht verwaltete Fenster mit neuem `ignore`/`float` freigeben bzw. schweben lassen, mindestens beim ersten Download nach dem Start.
4. **P8-N3:** Gesamtfrist je Anfrage, Panic-Schutz des Threads, verständliche WinHTTP-Fehlertexte, Backoff nur aus regulären Prüfungen, verwaiste `.tmp`-Dateien aufräumen.
5. **P8-N5:** Die Tests des Reviewers übernehmen, dazu Tests für die Thread-Schleife, den Panic-Neustart und WinHTTP unter Windows.
6. **P8-N2:** Pfeil-Glyphe, Spaltenbreiten, Status nach dem Speichern neu laden, Herkunft der Liste prüfen.
7. **P8-N4:** Doku und Kommentare angleichen.

## Begründung der Note
Die Umsetzung erfüllt den Wunsch des Auftraggebers vollständig und ist handwerklich sauber:
- Netzwerkcode im eigenen Thread hinter einem testbaren Trait;
- ein reiner, belastbarer Zeitplan;
- ein Cache, der kaputte Downloads nie übernimmt;
- eine korrekte, dokumentierte Vorrangsemantik;
- vorbildlich geringe Last im Leerlauf;
- eine gut benutzbare CLI und Oberfläche.

Meine Orakel- und Zeitplan-Property-Tests sowie der Shutdown-Test bestätigen das. Die echte Datei wird vollständig und schnell übernommen.

Dagegen steht P8-H1. Die Funktion holt standardmäßig eine Datei aus einem fremden Repository. Eine solche Datei, bösartig oder versehentlich kaputt, kann den Fenstermanager über die zweifache Regex-Kompilierung im Manager-Thread für Minuten blockieren oder in den Speicherüberlauf treiben. Das geschieht bei jedem Start erneut, weil die Datei vorher gecacht wird. Die Grenzen der Implementierung (4 MiB, 10 000 Regeln, 1 MiB je Regex) verhindern das nicht.

Dazu kommt P8-M1: Benutzerregeln, die eine Anwendung nur platzieren, verlieren nach dem Update still gegen die Community. Das widerspricht dem zentralen Versprechen „your rules always win“.

Rechnerisch ergibt sich **7.98 ≈ 8.0**, unter der Schwelle von 8.5.

Mit P8-H1 und P8-M1 behoben, inklusive Tests, und den niedrigen Befunden weitgehend erledigt, ist eine Note deutlich über 8.5 realistisch.

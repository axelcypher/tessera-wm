# Review Phase 1 – tessera-core (Versuch 7, Nachprüfung)
**Note: 8.9 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird der Phase-1-Teil von `ee8907f` („Close the low findings of phases 1, 3, 8 and 10“)
auf `dev` (Stand `9ae6702`): RV6-1 und T-4 aus `phase-1-attempt-6.md`. Der Kern selbst ist
unverändert, bis auf Doku in `core/src/wm/mod.rs` (`expire_pending`, `sync_maximized`) und
`core/src/event.rs` (`Effect::Unmaximize`). Die Korrektur von RV6-1 liegt im Daemon
(`Platform::release_hidden`, geprüft im Bericht zu Phase 3, Versuch 5); hier geprüft werden ihre
Wirkung auf die Garantien des Kerns und das Testgerüst (`core/src/wm/tests.rs`, `tests_rv6.rs`).
Kriterien, Gewichte und Format sind die der Versuche 5 und 6. Am Produktcode habe ich nichts
geändert.

Ergebnis:
- **RV6-1 ist behoben.** Der Wächter des Kerns (veraltete „maximiert“-Meldungen eines versteckten
  Fensters) hält jetzt auf jedem Weg, weil der Daemon das zurückgestellte Entmaximieren auch
  ausführt, wenn der Kern ein Fenster nicht mehr versteckt hält, ohne dass Tessera es gezeigt hat.
  Die vier RV6-1-Tests aus Versuch 6 sind grün, ihre Zusicherungen unverändert.
- **T-4 ist behoben, ohne ein Orakel abzuschwächen.** Das Gerüst stellt `Effect::Unmaximize` für
  versteckte und unsichtbare Fenster zurück wie der Daemon und führt es beim Zeigen durch Tessera
  oder bei der Freigabe aus; ein Neustart vergisst zurückgestellte Aufträge. Fenster, die maximiert
  ins Vollbild gingen, kehren nach mindestens einer Sekunde in die Maximierung zurück. Die Diffs von
  `tests.rs` und `tests_rv4.rs` ändern keine Prüfung, nur das Gerüst.
- **Das Gerüst hat Biss** (Mutationsläufe in einer Kopie des Workspace): Schalte ich die
  Freigabe-Ausführung ab (Daemon vor dem Fix), werden `rv4_random_sessions_ext_hide` **und**
  `_minimize`, die drei RV6-1-Minimalfälle und der Zwei-Minuten-Test rot. Setze ich die
  Mindestdauer des Vollbilds auf 0, wird `rv4_random_sessions_ext_hide` rot (der 400-ms-Wächter
  wie in Versuch 6): Der Übergang Vollbild → maximiert wird also wirklich erzeugt.
- **Property-Tests:** alle sechs (`random_sessions_*`, `rv3_random_sessions_ext_*`,
  `rv4_random_sessions_ext_*`) mit **300 000 Fällen je Test** grün (Release, 193 s).

Neu ist nur ein Doku-Rest (D-4, Niedrig). Rechnerisch **8.87 ≈ 8.9**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.9 | RV6-1 an der richtigen Stelle behoben (der Daemon erfüllt jetzt die Annahme, auf der der Wächter des Kerns beruht); 6 × 300 000 Fälle mit allen Orakeln grün, die Mutation zeigt, dass genau dieser Fix sie grün macht. Kein neuer Kernfehler. Verbleibend: Ist das Fenster bei der Freigabe unsichtbar, wird das Entmaximieren verworfen; der Kern bewertet es dann beim Zurückkommen neu (aufgegebene Fenster verlieren den Wächter in `detach`), in den Läufen ohne Fehler. |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.8 | Unverändert. Fehlende komorebi-Befehle wie in Versuch 6 (`workspace-layout-rule`, `toggle-workspace-float-override`, fensterbasierte Offsets, `cycle-empty-workspace`, `ensure-workspaces`). |
| Testqualität & Abdeckung | 15 % | 8.9 | Gerüst bildet das Zurückstellen und die Freigabe des Daemons nach, inklusive geparkter Fenster und Neustart; Vollbild → maximiert mit realistischer Mindestdauer; Reviewer-Tests übernommen (`tests_rv6.rs`), die früheren Schalter `RV6_FULLSCREEN_FAST`/`RV6_NO_SHOW_BYPASS` sind sauber entfernt. Restliche Vereinfachungen geprüft und ohne Wirkung (siehe „Prüfung des Gerüsts“). Abzug: `check_invariants` läuft weiterhin nur in Tests; die Freigabe-Logik des Gerüsts ist eine Kopie der des Managers und muss von Hand nachgeführt werden. |
| Performance / geringe Last | 10 % | 9.0 | Kern unverändert; keine neuen Pfade. |
| Codequalität | 10 % | 8.8 | Im Kern nur Doku. `Harness::release_hidden` und `toggle_fullscreen` sind lesbar und nennen das Daemon-Gegenstück; `forget_executor_state` an allen drei Stellen, an denen ein Handle neu vergeben wird. Die frühere Annahme „der Daemon entmaximiert beim Zeigen“ ist jetzt eine Zusage der Plattform-Schnittstelle (`Platform::release_hidden`). |
| Dokumentation | 10 % | 8.8 | `Effect::Unmaximize` (`event.rs:134-140`) und die Kommentare in `expire_pending` und `sync_maximized` beschreiben beide Wege (Tesseras Show, Freigabe). Rest: Die Modul-Doku `wm/mod.rs:47-51` sagt weiterhin, der Daemon führe solche Effekte „as part of the next `Effect::Show`“ aus (D-4). |

Rechnung: 0.35·8.9 + 0.20·8.8 + 0.15·8.9 + 0.10·9.0 + 0.10·8.8 + 0.10·8.8
= 3.115 + 1.760 + 1.335 + 0.900 + 0.880 + 0.880 = **8.87 ≈ 8.9**

## Status der Befunde aus Versuch 6
| ID | Status | Nachweis |
|---|---|---|
| RV6-1 (Niedrig) | **behoben** | Daemon: `manager.rs:964` (`release_hidden`), `win/platform.rs:798-806`, Simulation `sim.rs:1518-1524`; Kern-Doku `event.rs:134-140`, `wm/mod.rs:837-841`, `:927-930`. Tests `tests_rv6.rs`: `rv6_minimize_hiding_user_restores_released_maximized_window_later`, `rv6_case_minimize_deferred_unmaximize_monitor_gone_user_restore`, `rv6_case_hide_deferred_unmaximize_app_show`, `rv6_case_minimize_deferred_unmaximize_restart_user_restore` grün (Zusicherungen wie in `review-tests/phase-1-attempt-6.rs`). Mit abgeschalteter Freigabe-Ausführung (`MUT_NO_RELEASE`) alle vier rot. |
| T-4 (Niedrig) | **behoben** | `tests.rs:73-87` (Felder, `FULLSCREEN_MIN_MS`), `:235-270` (`Show` führt Zurückgestelltes aus), `:320-345` (`Restore`, `Unmaximize` stellt zurück), `:391-421` (`release_hidden`), `:424-475` (`forget_executor_state`, `toggle_fullscreen`), `:3439-3441` (Neustart vergisst Zurückgestelltes); Aufruf nach jedem Ereignis `:183`. Keine Änderung an Orakeln (`rv5_maximized_fills_monitor`, `arrangement`, `check_invariants`, Prüfungen in `run_ops*`). |
| `check_invariants` nur in Tests (aus Versuch 4/5) | **unverändert** | nicht Gegenstand. |

## Prüfung des Gerüsts (verdeckt es mehr als der Daemon?)
- **Zurückstellen:** Bedingung wie `WinPlatform::unmaximize` (`exec_hidden` ≙ `hidden`, dazu
  unsichtbar). Ausführung beim Zeigen nur, wenn das Fenster danach sichtbar ist (im
  Minimize-Modus zeigt der Daemon ein unsichtbares Fenster nicht), sonst bleibt es zurückgestellt
  – wie `show` mit `posted == false`.
- **Freigabe:** gleiche Auswahl wie im Manager (nicht mehr in `hidden_windows`, nicht geparkt),
  Ausführung nur bei sichtbarem Fenster – wie `release_hidden`.
- **Vollbild → maximiert:** Der Zeitsprung setzt die Gerüst-Zeit auf mindestens
  Eintritt + 1 s. Das verdeckt nur den Fall „Vollbild verlassen < 400 ms nach einem Entmaximieren“
  (Versuch 6: Artefakt am Wächter); mit Mindestdauer 0 findet der Test ihn wieder.
- **Vereinfachungen, die bleiben, mit eigener Mutation geprüft:**
  - `Effect::Restore` stellt im Gerüst immer normal her; Windows stellt ein minimiertes, vorher
    maximiertes Fenster maximiert her (`WPF_RESTORETOMAXIMIZED`). Mutation `MUT_RESTORE_MAX`
    (Restore minimierter Fenster behält die Maximierung, außer ein zurückgestelltes Entmaximieren
    läuft dahinter): alle 67 Tests mit `random_sessions`, `rv3_` bis `rv6_` im Namen bei 300 000
    Fällen grün. Kein Befund.
  - Das Gerüst meldet minimierte Fenster weiter als „maximiert“, der Daemon nicht (`IsZoomed`).
    Das ist strenger (der Wächter des Kerns bleibt im Gerüst länger relevant) und deckt nichts zu;
    die Daemon-Simulation bildet `IsZoomed` richtig ab.
  - `Effect::Restore` eines versteckten Fensters wird im Gerüst sofort ausgeführt, im Daemon
    zurückgestellt. Der Kern schickt `Restore` nur für vom Nutzer minimierte oder von der Anwendung
    gezeigte, freigegebene Fenster; ohne Befund.

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `9ae6702`; Windows 11, `cargo +1.97.0`.
- **Diffs gelesen:** `git show ee8907f` für `core/src/event.rs`, `core/src/wm/mod.rs`,
  `core/src/wm/tests.rs`, `tests_rv4.rs`, `tests_rv6.rs` (gegen
  `review-tests/phase-1-attempt-6.rs`), dazu die Daemon-Seite (`platform.rs`, `win/platform.rs`,
  `manager.rs`, `sim.rs`).
- `cargo +1.97.0 clippy -p tessera-core -p tessera-daemon -p tessera-config --all-targets --locked -- -D warnings` → sauber; `cargo fmt --all -- --check` → sauber.
- `cargo +1.97.0 test -p tessera-core --locked` → **289 bestanden**, 0 fehlgeschlagen, 1 ignoriert (`rv3_perf`).
- `PROPTEST_CASES=300000 … tessera_core-….exe random_sessions` (Release, 6 Threads) → alle sechs
  Property-Tests grün, 193 s.
- **Mutationsläufe** in einer Kopie des Workspace außerhalb des Repositorys (nur `core`, Schalter
  über Umgebungsvariablen, beschrieben in `review-tests/phase-1-attempt-7.rs`):
  - `MUT_NO_RELEASE`, 100 000 Fälle: `rv4_random_sessions_ext_hide` und `_minimize` rot, die drei
    RV6-1-Minimalfälle und `rv6_minimize_hiding_user_restores_released_maximized_window_later` rot;
  - `MUT_FS_MS=0`, 400 000 Fälle: `rv4_random_sessions_ext_hide` rot (Orakel „maximiert füllt den
    Monitor“), die übrigen fünf grün;
  - `MUT_RESTORE_MAX`, 300 000 Fälle: 67 von 67 grün.
- **Eigene Tests** `review-tests/phase-1-attempt-7.rs` (in der Kopie per `include!` am Ende von
  `tests.rs`): `rv7_release_runs_the_deferred_unmaximize` (grün; mit `MUT_NO_RELEASE` rot),
  `rv7_fullscreen_returns_to_the_maximized_state` (grün).

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**D-4 – Modul-Doku zu zurückgestellten Effekten veraltet**
- Fundstelle: `crates/core/src/wm/mod.rs:47-51`: „Neither must make a hidden window visible:
  platforms defer them until the window is shown (the Windows daemon applies them as part of the
  next [`Effect::Show`]).“
- Seit `ee8907f` führt der Daemon ein zurückgestelltes `Effect::Unmaximize` auch bei der Freigabe
  aus (`Platform::release_hidden`), und ein zurückgestelltes `Effect::Restore` verfällt dabei
  (`release_window`). `event.rs:134-140` beschreibt es richtig; die Modul-Doku sollte darauf
  verweisen.

## Was nur unter echtem Windows prüfbar ist
- Ob Windows beim Zurückholen eines minimierten, vorher maximierten Fensters aus der Taskleiste die
  Meldungen in der Reihenfolge schickt, die der Manager erwartet (Restore-Ereignis, dann
  `release_hidden`), und wie sichtbar der kurze maximierte Zwischenzustand ist (Phase 3, P3v5-N1).
- Wie oft Anwendungen ein von Tessera verstecktes Fenster selbst zeigen.
- Parken über einen echten Neustart mit echten virtuellen Desktops.

## Begründung der Note
`ee8907f` schließt RV6-1 auf der richtigen Seite (der Daemon hält die Zusage, auf der der Wächter
des Kerns beruht) und T-4 vollständig: Das Gerüst bildet das Zurückstellen und die Freigabe des
Daemons nach, bringt den Übergang Vollbild → maximiert zurück und schwächt kein Orakel ab.
Mutationsläufe zeigen, dass beide Gerüst-Änderungen echte Fehlerklassen finden würden;
6 × 300 000 Fälle sind grün. Neu ist nur ein Doku-Rest.

Rechnerisch **8.87 ≈ 8.9**. **BESTANDEN.**

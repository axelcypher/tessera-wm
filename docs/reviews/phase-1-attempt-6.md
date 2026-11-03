# Review Phase 1 – tessera-core (Versuch 6, Nachtrag)
**Note: 8.7 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Nachtrags-Review des Fix-Commits `4bcea24` (RV5-1 bis RV5-3, D-3, T-3 aus Versuch 5, 8.5) auf dem
Stand `d247904` (Branch `dev`). Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-1-attempt-6.rs`. Zum Ausführen lagen sie vorübergehend als
`crates/core/src/wm/tests_rv6.rs` vor (per `include!` am Ende von `tests.rs`), dazu eine Zeile am
Anfang von `Harness::apply` (`if rv6_hook(self, e) { return; }`); beides ist wieder entfernt.

**Ergebnis:**
- **RV5-1, RV5-2, RV5-3 und D-3 sind behoben**, jeweils mit den Tests aus Versuch 5 als
  Regressionstests (`tests_rv5.rs`, alle grün).
- **T-3 ist weitgehend behoben.** Der erweiterte Property-Test `rv4_random_sessions_ext_*` läuft
  ohne `#[ignore]` mit **allen** Orakeln in CI und nightly. Ich habe ihn mit **1 000 000 Fällen je
  Modus** gefahren (Release, 386 s): grün. Die Nightly-Größe (200 000 Fälle, alle sechs
  `random_sessions`-Tests) ist ebenfalls grün.
- **Die Änderungen am Testgerüst weichen kein Orakel auf.** Sie entfernen nur Zustände, die der
  Daemon nie meldet (maximiert *und* Vollbild), und `arrangement()` vergleicht jetzt zusätzlich
  `scratchpad_visible`, ist also strenger. Zwei Vereinfachungen bleiben, die ich mit einem
  eigenen Gerüst (`run_ops6`) geprüft habe:
  - **Rückkehr aus dem Vollbild in die Maximierung** (wie ein Browser mit F11): Das Gerüst des
    Projekts bildet sie nicht mehr ab. Mit realistischem Zeitabstand (≥ 1 s Vollbild) ist sie in
    300 000 Fällen je Modus grün. Ohne Zeitabstand fand ich zwei Fälle, die am 400-ms-Wächter
    liegen (Artefakt der Gerüst-Zeit, kein Befund).
  - **Zurückgestelltes Entmaximieren versteckter Fenster** (Daemon: `deferred_unmaximize`): Das
    Gerüst wendet `Effect::Unmaximize` weiter sofort an (Rest von T-3). Bilde ich den Daemon nach,
    findet der Test eine **neue Fehlerklasse (RV6-1, Niedrig)**: Ein verstecktes, maximiertes
    Fenster, das ohne `Show` von Tessera sichtbar wird, landet maximiert in seiner Kachel. Schließe
    ich genau diesen Weg aus, sind 300 000 Fälle je Modus grün.
- Die zwei neuen Code-Fixes aus T-3 (`floating_target_rect`, `unmaximize_before_move`) sind
  korrekt; eigener Verifikationstest grün.

Keine kritischen, hohen oder mittleren Befunde.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.7 | RV5-1 bis RV5-3 an der Ursache behoben, zwei weitere Fehler (maximiert geöffnete Floating-Fenster, verschobene maximierte Floating-Fenster) gefunden und behoben. 1 Mio. Fälle je Modus mit allen Orakeln ohne Fehler, keine Panics, kein Fensterverlust. Abzug: RV6-1 – der neue, an die Sichtbarkeit gekoppelte Wächter verschlechtert einen Randfall (Fenster wird ohne Tesseras `Show` sichtbar); die Garantie „nie ein maximiertes Fenster in eine Kachel“ gilt damit weiter nicht ausnahmslos. |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.8 | Neu: geparkte Fenster (andere virtuelle Desktops) überstehen Neustart und Monitor-Rundreise an ihrem Platz. Fehlende komorebi-Befehle unverändert (`workspace-layout-rule`, `toggle-workspace-float-override`, fensterbasierte Offsets, `cycle-empty-workspace`, `ensure-workspaces`). |
| Testqualität & Abdeckung | 15 % | 8.6 | Erweiterter Harness ohne `#[ignore]` mit allen Orakeln in CI und nightly; Gerüst hält Maximiert/Vollbild exklusiv; `scratchpad_visible` wird verglichen; alle Tests aus Versuch 5 übernommen, dazu zwei neue Minimalfälle. Abzug: Das Zurückstellen des Entmaximierens ist weiter nicht abgebildet (verdeckt RV6-1); die Rückkehr Vollbild → maximiert ist aus dem Gerüst gefallen. |
| Performance / geringe Last | 10 % | 9.0 | `rv3_perf` (Release, 300 Fenster, 200 Regex-Regeln, Windows, parallel laufende Builds anderer Agenten): Titeländerung 64 µs, Workspace-Wechsel 73 µs, Fokus 12 µs, Laufzeitregel 215 µs, `snapshot()` 98 µs, `session()` 75 µs. Mit Versuch 5 (Linux, anderer Rechner) nicht direkt vergleichbar; alle Werte liegen deutlich unter einer Millisekunde. Die neuen Pfade sind O(Fenster) pro Workspace (`blueprint_with_parked`) bzw. O(Wächter) pro Reconcile. |
| Codequalität | 10 % | 8.6 | Gut geschnitten: `arrangement_with_parked` wird von Park-Snapshot und Blueprint gemeinsam genutzt, `blueprint_with_parked` für Session und Monitor-Abbau, `unmaximize_before_move` an genau zwei Stellen. clippy `-D warnings` sauber, kein `unwrap` im Produktivcode. Abzug: Die Lebensdauer des Wächters hängt implizit an `known_visible` und an einer Annahme über den Daemon („er entmaximiert beim Zeigen“), die nur für Tesseras eigenes `Show` gilt (RV6-1). |
| Dokumentation | 10 % | 8.8 | D-3 erledigt: Doc-Kommentar von `update_info` wieder an seinem Platz, `sync_maximized` beschreibt versteckte Fenster und `unmaximize_before_move`, `docs/daemon.md` nennt Neustart, Monitor-Rundreise und den Verlust beim Schließen des Workspace. Rest: Der Satz „the platform ends the maximization when it shows them“ (`wm/mod.rs:924-927`) stimmt nur, wenn Tessera das Fenster zeigt. |

Rechnung: 0.35·8.7 + 0.20·8.8 + 0.15·8.6 + 0.10·9.0 + 0.10·8.6 + 0.10·8.8
= 3.045 + 1.760 + 1.290 + 0.900 + 0.860 + 0.880 = **8.735 ≈ 8.7**

## Status der Befunde aus Versuch 5
| ID | Status | Nachweis |
|---|---|---|
| RV5-1 (Niedrig) | **behoben** (neue Randwirkung RV6-1) | `wm/mod.rs:964-969`: Auch versteckte, nativ maximierte Fenster ohne Marker werden zum Entmaximieren aufgefordert. `wm/mod.rs:834-847`: Der Wächter (`unmaximizing`) wird verlängert, solange das Fenster als versteckt bekannt ist. Grün: `rv5_stacked_maximized_window_after_restart` und die drei `rv5_case_*`-Minimalfälle; meine `rv6_verify_stacked_maximized_window_after_restart_with_deferred_unmaximize` (gleicher Ablauf, Entmaximieren wie im Daemon erst beim Zeigen, dazwischen 15 s mit veralteten „maximiert“-Meldungen): grün. |
| RV5-2 (Niedrig) | **behoben** | `wm/events.rs:139-147`: Zeigt die Anwendung ein geparktes Fenster wieder, wird es aus `app_hidden` genommen. `rv5_minimize_hiding_app_show_while_on_other_desktop`, `rv5_case_minimize_app_hide_show_while_parked` grün. (`known_visible` wird dort nicht nachgeführt; das Uncloak setzt es ohnehin, kein Befund.) |
| RV5-3 (Niedrig) | **behoben** | `wm/monitors.rs:228-253` (`blueprint_with_parked`), `:262-273` (Ursprung geparkter Fenster beim Abbau des Monitors), `:453-468` (Park-Snapshot aus dem Blueprint beim Wiederanstecken); `wm/session.rs:96-114` (geparkte Fenster in der Session, Sticky und Scratchpad), `:255-265` (nach `restore_session` erneut parken), `:347`; `wm/events.rs:594-623` (`arrangement_with_parked`). Die drei RV5-3-Tests grün. |
| D-3 | **behoben** | `wm/events.rs:69-70` (Doc-Kommentar von `update_info`), `wm/mod.rs:913-930` (Doku von `sync_maximized`), `docs/daemon.md:311-321`. Die README-Zeile zu den Fallzahlen ist korrigiert. |
| T-3 | **weitgehend behoben** (Rest T-4) | `tests_rv4.rs:929-937` ohne `#[ignore]`; `.github/workflows/nightly.yml:36-41` (Filter `random_sessions` schließt `rv4_random_sessions_ext_*` ein, keine Ausschalt-Variablen); Gerüst: `tests.rs:317` (`Maximize` hebt Vollbild auf), `:1705` und `:3535` (Vollbild hebt Maximiert auf), `:3368` und `tests_rv4.rs:831` (kein natives Maximieren im Vollbild), `tests.rs:3802` (`scratchpad_visible`). Offen: `Effect::Unmaximize` wirkt im Gerüst weiter sofort (`tests.rs:297-301`); `check_invariants` läuft weiterhin nur in Tests. |

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `d247904`; Windows 11, `cargo +1.97.0`.
- `cargo +1.97.0 clippy -p tessera-core --all-targets --locked -- -D warnings` → sauber.
- `cargo +1.97.0 test -p tessera-core --locked` → **278 bestanden**, 0 fehlgeschlagen, 1 ignoriert (`rv3_perf`).
- **Property-Tests des Projekts (Release):**
  - `PROPTEST_CASES=200000 … random_sessions` (Nightly-Größe: `random_sessions_*`, `rv3_random_sessions_ext_*`, `rv4_random_sessions_ext_*`, je Modus) → grün, 120 s.
  - `PROPTEST_CASES=1000000 … rv4_random_sessions` (alle Orakel, auch „maximiert füllt Monitor“) → **grün**, 386 s.
- **Eigenes Gerüst `run_ops6`** (= `run_ops4` mit allen Orakeln, Release, je 300 000 Fälle):
  - *Vollbild → maximiert in einem Schritt*, mit 1 s Vollbilddauer: **grün** in beiden Modi. Ohne Zeitabstand (`RV6_FULLSCREEN_FAST`) zwei Minimalfälle nach 153 426 bzw. 201 574 Fällen: Ein Vollbildfenster mit Marker wird beim Abstecken seines Monitors mit `Unmaximize` belegt (für ein nicht gezoomtes Fenster ein No-op), und kehrt es innerhalb der nächsten 400 ms in die Maximierung zurück, gilt die Meldung als veraltet. Mit realistischer Zeit verschwindet das; kein Befund.
  - *Zurückgestelltes Entmaximieren* wie im Daemon: rot nach 12 749 (Minimize), 66 391 (Hide) und 261 993 (Minimize) Fällen; alle Minimalfälle sind RV6-1 (Fenster wird durch den Nutzer bzw. die Anwendung statt durch Tessera sichtbar). Mit `RV6_NO_SHOW_BYPASS` (Nutzer und Anwendung holen solche Fenster nicht zurück): **grün** in beiden Modi.
- **Eigene Einzeltests:** `rv6_verify_stacked_maximized_window_after_restart_with_deferred_unmaximize` (grün), `rv6_verify_floating_window_opened_maximized_keeps_its_place` (grün), `rv6_minimize_hiding_user_restores_hidden_maximized_window_later` (grün: ein gestapeltes, nicht vorderes Fenster wird gar nicht aufgefordert und bekommt beim Zurückholen den Marker), `rv6_minimize_hiding_user_restores_released_maximized_window_later` (**rot**, RV6-1), dazu die fünf Minimalfälle (`rv6_case_*`; die zwei Vollbild-Fälle grün mit Zeitabstand, die drei RV6-1-Fälle rot).
- **Code gelesen:** der vollständige Diff von `4bcea24` (Kern, Gerüst, Nightly, Doku) und, um Annahmen zu prüfen, `crates/daemon/src/win/platform.rs:295-400` (`show`, `unmaximize`, `unmaximize_now`).

## Stärken
- **Vollständige Abarbeitung mit Regressionstests:** Jeder Befund aus Versuch 5 hat seinen Test aus dem Review behalten; zwei weitere Fehler, die erst der strengere Harness sichtbar machte, sind ebenfalls behoben.
- **Ehrliches Gerüst:** Die Artefakte (maximiert und Vollbild zugleich) sind weg, ohne ein Orakel abzuschwächen; das Maxfill-Orakel läuft jetzt in CI und nightly mit. Die Projektangabe „3 × 300 000 Fälle je Test grün“ kann ich mit 1 Mio. Fällen bestätigen.
- **Parken ist jetzt dauerhaft:** Session und Monitor-Blueprints kennen geparkte Fenster, auch Sticky, Scratchpad und Floating; ein Fenster, das zurückkommt, während sein Monitor fehlt, folgt den anderen Fenstern seines Workspace.
- **Gemeinsame Bausteine statt Sonderfälle:** `arrangement_with_parked` und `blueprint_with_parked` werden an allen drei Stellen genutzt (Park-Snapshot, Session, Monitor-Abbau).

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**RV6-1 – Ein verstecktes, maximiertes Fenster, das ohne Tesseras `Show` sichtbar wird, landet maximiert in seiner Kachel (Folge des verlängerten Wächters aus RV5-1)** — BESTÄTIGT (Gerüst mit dem Zurückstellen des Daemons)
- Fundstellen:
  - `crates/core/src/wm/mod.rs:834-847`: Der Wächter `unmaximizing` gilt, solange `known_visible == false`, und danach noch 400 ms; so lange zählt jede „maximiert“-Meldung als veraltet (`wm/events.rs:79`, `wm/mod.rs:956-957`).
  - `crates/daemon/src/win/platform.rs:369-376`: Das Entmaximieren eines versteckten Fensters wird zurückgestellt und nur in `show` ausgeführt (`:302`, `:324-330`), also nur, wenn **Tessera** das Fenster zeigt.
  - Wird das Fenster anders sichtbar – im Minimize-Modus über die Taskleiste oder Alt+Tab, im Hide-Modus durch die Anwendung selbst (`ShowWindow`, z. B. beim Klick auf eine Benachrichtigung) –, bleibt es maximiert. Der Kern hält die Meldung beim Zurückholen für veraltet, positioniert es in die Kachel (`desired_layout`) und gibt ihm erst 400 ms später den Marker; dann bleibt es maximiert in Kachelgröße.
- Auslöser für die Aufforderung an ein verstecktes Fenster: Es verliert den Marker, während es versteckt ist (Monitor abgesteckt, Container auf einen anderen Monitor gezogen, nach einem Neustart).
- Tests: `rv6_minimize_hiding_user_restores_released_maximized_window_later` (Monitor abgesteckt, Nutzer holt das Fenster **zwei Minuten später** zurück: maximiert bei `(1000, 28, 1000×772)`); Minimalfälle `rv6_case_minimize_deferred_unmaximize_monitor_gone_user_restore`, `rv6_case_hide_deferred_unmaximize_app_show`, `rv6_case_minimize_deferred_unmaximize_restart_user_restore`.
- Einordnung: Vor `4bcea24` lief der Wächter nach 400 ms ab; die Meldung beim späteren Zurückholen gab dem Fenster den Marker, es blieb bildschirmfüllend (aus dem Code abgeleitet, nicht gegen den alten Stand ausgeführt). Für diesen Weg ist der Fix also eine Verschlechterung; für den Weg über Tesseras eigenes `Show` (RV5-1) eine Verbesserung.
- Niedrig, weil es einen Markerverlust während des Versteckens (Monitorwechsel, Ziehen eines Stapels, Neustart) **und** ein Zurückholen am Tessera vorbei braucht; ein Doppelklick auf die Titelleiste behebt es. Beim nächsten `Show` durch Tessera führt der Daemon das alte Entmaximieren dann doch noch aus, auch wenn das Fenster inzwischen den Marker hat.
- Fix (Vorschlag):
  - Kern: Bei einer Wiederherstellungs- oder Show-Meldung, die nicht Tesseras eigenes Echo ist, den Wächter verwerfen und die Meldung ernst nehmen (Marker oder erneutes `Unmaximize`).
  - Daemon: ein zurückgestelltes Entmaximieren auch ausführen (oder verwerfen), wenn das Fenster auf anderem Weg sichtbar bzw. wiederhergestellt wird, und den Eintrag in `hidden` dabei aufräumen.
  - Gerüst: `Effect::Unmaximize` für versteckte Fenster bis zu Tesseras `Show` zurückstellen (wie `rv6_hook`), damit der Property-Test diese Klasse findet.

**T-4 – Testlücken im Gerüst (Rest von T-3)**
- `tests.rs:297-301`: `Effect::Unmaximize` wirkt auf versteckte Fenster sofort. Dadurch prüft kein Projekt-Test den neuen Wächter aus RV5-1; RV6-1 bleibt unsichtbar.
- `tests.rs:1705`, `:3535`: Vollbild hebt die Maximierung auf, beim Verlassen des Vollbilds kehrt sie nie zurück. Der häufige Übergang „Vollbild → maximiert“ (F11 in einem maximierten Browser) wird nicht mehr erzeugt. Mit meinem Gerüst ist er grün (300 000 Fälle je Modus), sollte aber im Projekt-Gerüst stehen, mit einer Mindestdauer des Vollbilds (Zeit des Gerüsts).
- `check_invariants` läuft weiterhin nur in Tests (aus Versuch 4/5, nicht Gegenstand).

## Was nur unter echtem Windows prüfbar ist
- Ob Windows das zurückgestellte `SW_SHOWNOACTIVATE` hinter dem Zeigen tatsächlich in der erwarteten Reihenfolge ausführt (`platform.rs:324-330`) – im Minimize-Modus prüft `unmaximize_now` `IsIconic` unmittelbar nach dem asynchronen Zeigen und könnte noch „minimiert“ sehen (dann nur `RestoreToNormal`). Das ist Daemon-Code (Phase 3), hier nur als Annahme des Kerns relevant.
- Wie oft Anwendungen ihr verstecktes Fenster selbst zeigen (Häufigkeit von RV6-1 im Hide-Modus).
- Parken über einen echten Neustart mit `restore_session` und echten virtuellen Desktops (Cloak-Meldungen des Shell).

## Begründung der Note
`4bcea24` arbeitet alle fünf Punkte aus Versuch 5 an der Ursache ab und findet nebenbei zwei
weitere echte Fehler. Der erweiterte Property-Test läuft jetzt mit allen Orakeln in CI und nightly;
1 Mio. Fälle je Modus sind grün, und die Änderungen am Gerüst weichen kein Orakel auf. Neu ist nur
ein niedriger Befund (RV6-1), den erst ein Gerüst mit dem Zurückstellen des Daemons zeigt; er
betrifft einen seltenen Weg und ist mit einem Klick behoben.

Rechnerisch **8.735 ≈ 8.7**. Höher nicht, weil RV6-1 eine Randwirkung des Fixes selbst ist und
das Gerüst die dafür nötige Daemon-Eigenschaft weiter nicht abbildet. **BESTANDEN.**

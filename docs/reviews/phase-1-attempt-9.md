# Review Phase 1 – tessera-core (Versuch 9, Nachprüfung)
**Note: 8.8 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft werden die Kernteile von `ea1d40a`, auf `dev` zusammengeführt (Stand `9b1a5aa`). Dazu
gehören die Korrekturen P1v8-N1 bis N4 und T-5 sowie vier Fälle, die der Umsetzer unterwegs
gefunden hat:
- `sync_maximized` nach `release_app_hidden`;
- ein Marker-Inhaber, dessen Maximiert-Meldung noch aussteht;
- das späte Echo beim Minimieren eines geparkten Fensters;
- `adopt_minimized` auf einem anderen virtuellen Desktop.

Geprüft werden außerdem die Änderungen am Testgerüst, besonders die beiden neuen Ausnahmen für
mehrdeutige Fälle mit Verzögerungen. Die Daemon-Seite bewertet `phase-3-attempt-7.md`, die
Stapel-Gruppen `phase-13-attempt-3.md`. Kriterien, Gewichte und Format sind die der Versuche 5
bis 8. Am Produktcode habe ich nichts geändert.

Ergebnis:
- **Alle Befunde aus Versuch 8 sind behoben** (Tabelle unten). Die übernommenen Reviewer-Tests sind
  grün. Die Sitzungsdatei bleibt in beide Richtungen kompatibel (eigener Test).
- **Alle regulären Property-Tests sind mit je 300 000 Fällen grün**, `rv4_*` auch mit
  `RV4_DELAYS`. Dazu ist `layered_rules_with_coverage` mit 20 000 Fällen grün.
- **Die beiden ausgenommenen Fälle sind gerechtfertigt.** Ohne die Ausnahmen finden die
  Property-Tests in wenigen tausend Fällen Fehlschläge. Alle sieben Minimalfälle, die ich
  untersucht habe, folgen einem von zwei Mustern, und in beiden fehlt die Information auch dem
  echten Daemon. Einen verdeckten Kernfehler habe ich nicht gefunden. Für den Nutzer sichtbar
  falsch kann (b) sein: Ein Fenster, das sich gerade in den Tray geschlossen hat, kommt wieder.
  Das ist selten. Siehe den eigenen Abschnitt unten.
- **Neu, Niedrig:**
  - P1v9-N1: Maximiert der Nutzer ein Fenster innerhalb von 400 ms, nachdem Tessera dessen
    Maximierung beendet hat, gilt die Meldung als veraltet. Eine Neuordnung in dieser Zeit
    schiebt das maximierte Fenster in eine Kachel. Gefunden mit `RV4_DELAYS` nach 209 676 Fällen.
  - P1v9-N2: Die acht übernommenen Regressionstests `p1v8_rv4_delays_*` laufen ohne die
    Umgebungsvariable `RV4_DELAYS` ohne Verzögerungen. Sie prüfen die behobenen Abläufe also in
    keinem regulären Lauf, und `RV4_DELAYS` setzt kein Lauf.

Rechnerisch **8.84 ≈ 8.8**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.8 | P1v8-N1 bis N4 an der richtigen Stelle behoben, dazu vier weitere seltene Fälle der Maximierung und des Parkens. 10 × 300 000 Fälle grün (8 Tests, `rv4_*` zusätzlich mit Verzögerungen). Abzug: P1v9-N1 (Wächterzeit von 400 ms verschluckt eine sofortige Maximierung durch den Nutzer; etwa 1 Fall auf 800 000 mit Verzögerungen). Die mehrdeutigen Fälle (a) und (b) sind Grenzen der Information, keine Kernfehler. |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.8 | Unverändert. |
| Testqualität & Abdeckung | 15 % | 8.7 | T-5 behoben. Das Gerüst meldet jetzt die Zustandswechsel von `Maximize`/`Unmaximize` und vor Nutzeränderungen. Die Wiederherstellungsliste entspricht der des Daemons (`exec_hidden`, freigegebene minimierte Fenster). Der Stapel-Ausschluss ist entfernt. Die Ausnahmen (a) und (b) sind nötig und als „ambiguous“ benannt. Abzüge: P1v9-N2 (acht Regressionstests ohne Wirkung im regulären Lauf); (b) gilt bis die Anwendung das Fenster wieder zeigt, also auch für spätere, eindeutige Teile der Sitzung. |
| Performance / geringe Last | 10 % | 9.0 | Ein `BTreeSet` mehr (`parked_maximized`), eine Bedingung in `on_minimized`; vernachlässigbar. |
| Codequalität | 10 % | 8.9 | Die Korrekturen sind klein und kommentiert: `parked_maximized` neben `park_snapshots`, das Wieder-Setzen von `app_hidden` in `restore_session` mit Begründung, `update_settings(…, now_ms)` wie die übrigen Einstiege. Die Reihenfolge `release_app_hidden` → `sync_maximized` ist begründet. |
| Dokumentation | 10 % | 9.0 | `Effect::Maximize` sagt jetzt, was der Daemon mit unsichtbaren und minimierten Fenstern tut (T-5). Das CHANGELOG beschreibt jede Korrektur für den Nutzer. Klein: Die Grenze (b) gilt auch im Standardmodus `hide` und steht nur im Testgerüst, nicht in der Nutzer-Doku. |

Rechnung: 0.35·8.8 + 0.20·8.8 + 0.15·8.7 + 0.10·9.0 + 0.10·8.9 + 0.10·9.0
= 3.080 + 1.760 + 1.305 + 0.900 + 0.890 + 0.900 = **8.835 ≈ 8.8**

## Status der Befunde aus Versuch 8
| ID | Status | Nachweis |
|---|---|---|
| P1v8-N1 (Niedrig) | **behoben** | `SessionState::app_hidden` mit `#[serde(default)]` (`crates/core/src/snapshot.rs:231-235`). Geschrieben in `session()` (`wm/session.rs:123`). In `restore_session` wieder gesetzt, nur solange das Fenster unsichtbar, nicht minimiert und als versteckt bekannt ist (`session.rs:272-279`; dazu `self_hidden = Minimize`). Der Ausschluss in `tests_stack.rs` ist entfernt. Test `p1v8_restart_keeps_a_window_its_application_hid_out_of_view` grün. Kompatibilität: siehe unten. |
| P1v8-N2 (Niedrig) | **behoben** | `events.rs:41-46` übernimmt die Zustandsmeldung des nicht verwalteten Vordergrundfensters. Der Daemon meldet sie (`daemon/src/manager.rs:1109-1122`, `foreground_info` `wm/mod.rs:478-483`). Test `p1v8_managed_again_while_maximized_keeps_its_place` grün. Daemon-Seite: `phase-3-attempt-7.md`. |
| P1v8-N3 (Niedrig) | **behoben** | `park` merkt den Marker (`events.rs:590-600`), `unpark` setzt ihn wieder oder beendet die Maximierung, wenn der Arbeitsbereich inzwischen einen anderen Marker hat (`events.rs:657-678`). `forget` und das Minimieren im geparkten Zustand räumen auf (`mod.rs:1077`, `events.rs:401`). Test `p1v8_unstack_after_a_desktop_trip_while_maximized` grün. |
| P1v8-N4 (Niedrig) | **behoben** | `update_settings(settings, now_ms)` setzt die Zeit und lässt Erwartungen ablaufen (`mod.rs:531-534`). Aufrufer `manager.rs:463`, `:1463`. Test `p1v8_reload_after_idle_does_not_take_its_own_show_for_the_window` grün. |
| T-5 (Niedrig) | **behoben** | Das Gerüst lässt unsichtbare Fenster bei `Maximize` in Ruhe und stellt minimierte wieder her (`tests.rs:387-411`), wie `WinPlatform::apply`. Doku `event.rs:129-131`. Test `p1v8_t5_open_case_b_a_hidden_window_is_not_maximized` grün. |
| `check_invariants` nur in Tests | **unverändert** | nicht Gegenstand. |

Die vier unterwegs gefundenen Fälle habe ich nachvollzogen:
- **`sync_maximized` nach `release_app_hidden`** (`mod.rs:1490-1493`): Die Freigabe kann ein
  maximiertes Stapelfenster nach vorn bringen. Erst danach werden die Marker abgeglichen. Test
  `p1v8_maximized_window_brought_to_the_front_by_a_release_keeps_its_maximization` grün.
- **Marker-Inhaber mit ausstehender Meldung** (`events.rs:121-129`, `mod.rs:968-972`): Statt
  „gemeldet maximiert“ gilt jetzt „nicht im Vollbild“. Ein unnötiges `Unmaximize` an ein nicht
  maximiertes Fenster ist im Daemon wirkungslos (`unmaximize_now` prüft `IsZoomed`). Tests
  `p1v8_rv4_delays_workspace_moved_right_after_toggle_maximize` und
  `…_two_maximizations_before_the_first_report`; sie wirken nur mit `RV4_DELAYS` (P1v9-N2).
- **Spätes Minimieren-Echo eines geparkten Fensters** (`events.rs:385-395`): Ein geparktes Fenster,
  das Tessera per Minimieren versteckt hält, kann der Nutzer nicht noch einmal minimieren. Die
  Ausnahme trifft also nur das eigene Echo.
- **`adopt_minimized` auf einem anderen Desktop** (`session.rs:310`): Das Fenster wird so
  beurteilt, wie es bei der Rückkehr aussieht (nicht verhüllt). Das passt zu `unpark`.

## Kompatibilität der Sitzungsdatei
- **Alte Sitzung, neue Version:** `app_hidden` hat `#[serde(default)]`; eine Sitzung ohne das Feld
  lädt mit leerer Liste, alles andere bleibt gleich. `restore_session` verhält sich dann wie vor dem
  Fix: Das Fenster gilt als von Tessera versteckt (`p1v9_obs_restart_from_a_session_without_app_hidden`:
  „managed true, app_hidden false, listed as hidden true“). Besser kann es aus einer alten Datei
  nicht werden.
- **Neue Sitzung, alte Version:** `SessionState` lehnt unbekannte Felder nicht ab (kein
  `deny_unknown_fields` in `snapshot.rs`). Eine ältere Version liest die Datei und ignoriert
  `app_hidden`; sie hat dann den alten Fehler P1v8-N1, mehr nicht.
- Beides belegt `p1v9_ok_session_file_is_compatible_in_both_directions`: Ein unbekanntes
  zusätzliches Feld wird ignoriert, ein fehlendes `app_hidden` ergibt eine leere Liste.

## Die zwei ausgenommenen Fälle
Das Gerüst markiert zwei Fälle mit verzögerten Echos als mehrdeutig:
- (a) `ambiguous_minimized`: Der Nutzer minimiert im Modus `minimize`, während Meldungen zum
  Fenster ausstehen. Nur das Orakel „von Tessera minimierte Fenster bleiben verwaltet“ nimmt das
  Fenster aus (`tests.rs:3486-3497`), bis es wiederhergestellt ist.
- (b) `ambiguous_app_hidden`: Die Anwendung versteckt das Fenster, während Meldungen zu ihm
  ausstehen. Das Orakel „von der Anwendung versteckte Fenster bleiben unsichtbar“ nimmt es aus
  (`tests_rv4.rs:685-692`), bis die Anwendung es wieder zeigt.

**Vorgehen.** Ich habe beide Markierungen im Worktree per Umgebungsvariable abschaltbar gemacht
(nur `tests.rs`, danach zurückgesetzt). Dann habe ich `rv4_*` mit `RV4_DELAYS` und 300 000 Fällen
je Lauf gestartet:
- ohne beide Markierungen: Modus `hide` 2 Läufe, rot nach 22 033 bzw. 24 304 Fällen; Modus
  `minimize` 2 Läufe, rot nach 20 099 bzw. 12 608 Fällen;
- mit einer engeren Markierung für (b), die nur ausstehende Sichtbarkeitsmeldungen zählt
  (`Shown`/`Hidden`/`Restored`/`Minimized`): Modus `hide` 2 Läufe, rot nach 6 107 bzw. 30 486
  Fällen;
- die Stapel-Property-Tests ohne beide Markierungen: 2 × 300 000 grün.

**Die Minimalfälle**, als Tests in `review-tests/phase-1-attempt-9.rs` (`p1v9_case_*`):
- (a) `[Delay, Spawn(9), Minimize(9), Delay(true)]`: Der Nutzer minimiert ein Fenster, dessen
  `Shown`-Meldung noch aussteht. Der Kern sieht es erst minimiert und verwaltet es nicht. Das
  Orakel erwartet „von Tessera minimiert, also verwaltet“, obwohl der Nutzer minimiert hat.
  Der zweite Fall (`unmanage` nach einem solchen Minimieren) ist der übernommene
  `p1v8_rv4_delays_ambiguous_minimize_of_the_user_then_unmanage`. **Gerechtfertigt:** Das Fenster
  wird beim Wiederherstellen verwaltet (`on_restored` → `try_manage`) und geht nicht verloren.
- (b) vier Fälle, alle nach demselben Muster (Spur mit `TESSERA_TRACE`):
  1. Für das Fenster steht eine Meldung aus, etwa das `Focused` eines `Focus`-Effekts.
  2. Die Anwendung versteckt das Fenster. Seine `Hidden`-Meldung reiht sich dahinter ein, denn die
     Meldungen eines Fensters kommen in Reihenfolge.
  3. Bevor sie ankommt, versteckt Tessera das Fenster und zeigt es wieder (`focus-app`,
     `focus-workspace`, Monitorwechsel). Das Zeigen macht das Verstecken der Anwendung rückgängig.
  4. Der Daemon liest den Zustand erst beim Verarbeiten, also „sichtbar“. Der Kern kann die
     Meldung nur als Echo seines eigenen `Hide` verstehen.

  Die engere Markierung reicht nicht, weil auch eine ausstehende `Focused`-Meldung die
  `Hidden`-Meldung hinter sich hält.

**Urteil:**
- **Gerechtfertigt, kein verdeckter Kernfehler.** In beiden Mustern fehlt dem echten Daemon
  dieselbe Information: Er liest den Zustand beim Verarbeiten, und bei (b) ist das Verstecken der
  Anwendung durch Tesseras späteres Zeigen schon überschrieben. Im Modus `hide` meldet Windows ein
  `SW_HIDE` auf ein schon unsichtbares Fenster gar nicht. Die Begründung „kept rather than lost“
  stimmt: In keinem Fall geht ein Fenster verloren.
- **Für den Nutzer sichtbar falsch** kann nur (b) sein. Ein Fenster, das sich gerade in den Tray
  geschlossen hat, erscheint wieder, wenn Tessera es innerhalb der Meldungslaufzeit versteckt und
  zeigt. Das braucht zwei Arbeitsbereichswechsel oder `focus-app` innerhalb weniger Millisekunden
  und lässt sich durch erneutes Schließen beheben. Das ist vertretbar. Es gilt aber auch im
  Standardmodus `hide` und steht nur im Gerüst (`tests.rs:84-90`), nicht in der Nutzer-Doku.
- **Etwas zu breit:** Die Markierung (b) gilt, bis die Anwendung das Fenster wieder zeigt. Ein
  späterer, eindeutiger Fehler mit demselben Fenster bliebe in dieser Sitzung unentdeckt. Eine
  engere Regel, die die Markierung aufhebt, sobald der Kern das Verstecken nachweislich gesehen hat,
  wäre schärfer. Wegen des stillen `SW_HIDE` im Modus `hide` ist sie aber nicht einfach zu
  formulieren. Das ist kein eigener Befund.

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `9b1a5aa`; Windows 11, `cargo +1.97.0`, 24
  logische Kerne. Freier Platz auf F: 82 GB vor den Builds.
- **Diffs gelesen:** `git show ea1d40a` (Kern: `event.rs`, `snapshot.rs`, `wm/events.rs`,
  `wm/mod.rs`, `wm/session.rs`, `tests.rs`, `tests_rv4.rs`, `tests_rv8.rs`, `tests_stack.rs`,
  Regressionsdatei); dazu `update_info` (`events.rs:74-142`), `expire_pending` und
  `sync_maximized` (`mod.rs:855-1010`) sowie `Manager::take_over` und die Pflege der
  Wiederherstellungsliste (`manager.rs:340-560`, `:936-985`).
- **Lints:** `cargo +1.97.0 fmt --all -- --check` sauber;
  `cargo +1.97.0 clippy -p tessera-core -p tessera-daemon --all-targets --locked -- -D warnings`
  sauber.
- `tessera-core` (Release, Standardgröße): 347 bestanden, 0 fehlgeschlagen, 1 ignoriert (`rv3_perf`).
- **Property-Tests** (Release, `PROPTEST_CASES=300000`, ein Prozess je Test, ohne Ausschluss):
  - `random_sessions_hide` (145 s) und `_minimize` (146 s);
  - `rv3_random_sessions_ext_hide` (129 s) und `_minimize` (130 s);
  - `rv4_random_sessions_ext_hide` (113 s) und `_minimize` (116 s);
  - `stack_group_random_sessions_hide` (227 s) und `_minimize` (237 s);
  - mit `RV4_DELAYS=1`: `rv4_random_sessions_ext_hide` (120 s) und `_minimize` (130 s).

  Alle 10 Läufe grün. Dazu `layered_rules_with_coverage_follow_the_oracle` mit 20 000 Fällen
  grün (1,7 s).
- **Versuche zu den Ausnahmen** (siehe oben): 10 weitere Läufe mit `RV4_DELAYS`. Einer davon
  (engere Markierung, Modus `minimize`, die Markierung spielt im Fall keine Rolle) fand P1v9-N1
  nach 209 676 Fällen; der zweite Lauf dieser Art war mit 300 000 Fällen grün.
- **Eigene Tests:** `review-tests/phase-1-attempt-9.rs`, für den Lauf per `include!` am Ende von
  `crates/core/src/wm/tests.rs` eingebunden:
  - grün: `p1v9_ok_session_file_is_compatible_in_both_directions`,
    `p1v9_obs_restart_from_a_session_without_app_hidden`;
  - rot mit `RV4_DELAYS=1`, ohne die Variable grün (P1v9-N2):
    `p1v9_bug_rv4_delays_toggle_maximize_close_workspace_native_maximize` (P1v9-N1);
  - `p1v9_case_*`: die Minimalfälle zu (a) und (b). Grün mit den Markierungen von `ea1d40a`, rot
    mit den Schaltern `REVIEW_NO_AMBIG`/`REVIEW_NARROW_AMBIG`/`REVIEW_NO_AMBIG_MIN`. Diese gab es
    nur im Worktree.
- **Aufräumen:** `tests.rs` zurückgesetzt (`include!`, Schalter), von proptest angelegte Einträge
  entfernt, `cargo clean` am Ende.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P1v9-N1 – Eine Maximierung durch den Nutzer kurz nach Tesseras Entmaximieren wird in eine Kachel geschoben**
- Fundstelle: `crates/core/src/wm/events.rs:79-84` (`update_info`: „maximiert“ gilt während
  `unmaximizing` als veraltet); `crates/core/src/wm/mod.rs:88` (`UNMAXIMIZE_GUARD_MS = 400`);
  `:982-984` (`sync_maximized` überspringt das Fenster während der Wächterzeit, `desired_layout`
  positioniert es).
- **BESTÄTIGT** (`p1v9_bug_rv4_delays_toggle_maximize_close_workspace_native_maximize`, nur mit
  `RV4_DELAYS`; gefunden von `rv4_random_sessions_ext_minimize`):
  1. `toggle-maximize` maximiert das Fenster.
  2. `close-workspace` verschiebt es und beendet die Maximierung (`Unmaximize`, Wächter 400 ms).
     Beide Zustandswechsel sind ausgeführt, ihre Meldungen stehen aus.
  3. Der Nutzer maximiert das Fenster gleich wieder über die Titelleiste. Die Meldung „maximiert“
     kommt während der Wächterzeit an und gilt als veraltet. Der Kern speichert „maximiert“, setzt
     aber keinen Marker.
  4. Ein neues Fenster öffnet sich: Das maximierte Fenster wird auf eine halbe Kachel positioniert
     und bleibt maximiert. Die späten Meldungen ändern den Zustand nicht mehr, der Daemon meldet
     also nichts.
- Nach Ablauf der Wächterzeit setzt `sync_maximized` beim nächsten Abgleich den Marker. Das
  Fenster ist dann aber schon in Kachelgröße maximiert, und Tessera positioniert es nicht mehr.
- Real braucht es: eine Maximierung durch den Nutzer innerhalb von 400 ms nach Tesseras Ende der
  Maximierung desselben Fensters, und eine Neuordnung des Arbeitsbereichs in dieser Zeit. Sehr
  selten; der Nutzer behebt es mit Wiederherstellen und erneutem Maximieren.
- Verwandt mit den in `ea1d40a` behobenen Fällen
  `p1v8_rv4_delays_maximized_again_right_after_tesseras_unmaximize` und
  `…_two_maximizations_before_the_first_report`.
- Fix (eine der Möglichkeiten):
  - Während der Wächterzeit ein Fenster nicht positionieren, dessen gespeicherter Zustand
    „maximiert“ ist. Die Meldung des Entmaximierens oder der Ablauf entscheidet dann.
  - Oder beim Ablauf des Wächters sofort abgleichen. Der Kern meldet dazu dem Manager die nächste
    Frist, wie bei den Erwartungen.

**P1v9-N2 – Die Regressionstests der `RV4_DELAYS`-Fälle laufen regulär ohne Verzögerungen**
- Fundstelle: `crates/core/src/wm/tests_rv4.rs:835-843`: `Delay`, `TimeJump` und
  `SpawnBatched` wirken nur, wenn die Umgebungsvariable `RV4_DELAYS` gesetzt ist, sonst sind sie
  leer. Betroffen sind die acht Tests `p1v8_rv4_delays_*` in `crates/core/src/wm/tests_rv8.rs`
  (Zeilen 18, 294, 316, 373, 394, 417, 439, 458), die über `run_ops4` laufen.
- Nur zwei der acht Kommentare sagen das („The delays only take effect with `RV4_DELAYS`“).
  Kein regulärer Lauf und kein Workflow setzt die Variable; sie steht nur in Tests und Berichten.
- Folge: Die Tests decken die Korrekturen aus `ea1d40a` nicht ab, die sie belegen sollen.
  Beispiele: der Marker-Inhaber mit ausstehender Meldung, das späte Echo eines geparkten Fensters,
  die Zustandsmeldung vor einer Nutzeränderung. Eine Regression fiele nur in einem manuellen Lauf
  mit `RV4_DELAYS` auf. Mein Test zu P1v9-N1 zeigt den Effekt: ohne Variable grün, mit ihr rot.
- Fix: `run_ops4` einen Parameter für die Verzögerungen geben, der für diese Tests fest gesetzt
  ist, statt die Umgebung zu lesen. Den Property-Test mit Verzögerungen zusätzlich in den
  nächtlichen Lauf aufnehmen, auch mit kleinerer Fallzahl.

## Nur unter echtem Windows prüfbar
- P1v9-N1: wie schnell Anwendungen ein `SW_SHOWNOACTIVATE` zum Entmaximieren ausführen, also wie
  oft eine Maximierung durch den Nutzer in die 400 ms fällt.
- (b): wie lange die Meldungen eines Fensters im Daemon unterwegs sind, wenn er beschäftigt ist.

## Begründung der Note
`ea1d40a` behebt alle Befunde aus Versuch 8 vollständig und an den richtigen Stellen, dazu vier
weitere seltene Fälle. Die Sitzungsdatei bleibt kompatibel. Das Testgerüst bildet den Daemon jetzt
genauer ab (T-5, Zustandsmeldungen, Wiederherstellungsliste). Die beiden neuen Ausnahmen sind
gerechtfertigt: Sie decken echte Informationsgrenzen ab, keinen Kernfehler. Abzüge gibt es für einen
weiteren seltenen Maximierungsfall (P1v9-N1) und für Regressionstests, die ohne Umgebungsvariable
nichts von dem prüfen, wofür sie stehen (P1v9-N2).

Rechnerisch **8.835 ≈ 8.8**. **BESTANDEN.**

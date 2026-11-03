# Review Phase 1 – tessera-core (Versuch 8, Nachprüfung)
**Note: 8.7 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft werden die Kernteile der Korrekturen seit Versuch 7 auf `dev` (Stand `28e2418`):
- `73102ad`: D-4, die Modul-Doku von `wm/mod.rs`. Die Regeländerung P8v6-N1 bewertet
  `phase-8-attempt-7.md`, die Daemon-Seite von P3v5-N1 `phase-3-attempt-6.md`.
- Die Kernänderungen der Stapel-Gruppen (`3a6c1ce`, bewertet in `phase-13-attempt-2.md`) in ihrer
  Wechselwirkung mit dem Kern.
- Der Ausschluss in `8144c6c`.
- Der offene Fall (b) aus `docs/reviews/README.md`: der einmalige Fehlschlag von
  `rv4_random_sessions_ext_hide` mit dem Orakel „maximiert füllt den Monitor“.

Kriterien, Gewichte und Format sind die der Versuche 5 bis 7. Am Produktcode habe ich nichts
geändert.

Ergebnis:
- **D-4 ist behoben** (`wm/mod.rs:51-56`). Die Modul-Doku nennt die Freigabe
  (`Platform::release_hidden`) und das sofortige Ändern der Platzierung bei minimiert versteckten
  Fenstern.
- **Der Ausschluss in `8144c6c` verdeckt einen echten, seltenen Kernfehler** (P1v8-N1, Niedrig).
  Im Modus `minimize` gilt: Stellt der Nutzer ein Fenster wieder her, während Tesseras
  Minimieren-Echo aussteht, und versteckt die Anwendung es danach, dann führt die alte Instanz es
  als `app_hidden`. Dieses Wissen überlebt den Neustart nicht. Die neue Instanz übernimmt das
  Fenster als von Tessera versteckt und hält es später für sichtbar, obwohl es unsichtbar ist.
- **Fall (b) ist gefunden.** Ich habe ihn in 8 parallelen Läufen zu je 600 000 Fällen nach 493 502
  Fällen wieder erzeugt. Der Minimalfall ist ein Artefakt des Testgerüsts (T-5, Niedrig): Das
  Gerüst maximiert ein unsichtbares Fenster, der Daemon tut das nicht. Mit der Regel des Daemons im
  Gerüst ist der Fall grün.
- **Bei der Suche nach (b) fanden die Property-Tests zwei echte Kernfehler** derselben Orakelklasse
  (je ein maximiertes Fenster in Kachelgröße):
  - P1v8-N2 (Niedrig): `manage` eines Fensters, das der Nutzer maximiert hat, während Tessera es
    nicht verwaltete, dreimal gefunden. Wahrscheinlich war dies der ursprüngliche einmalige
    Fehlschlag.
  - P1v8-N3 (Niedrig): Ein maximiertes Fenster hinter einem anderen im Stapel verliert beim Parken
    auf einem anderen virtuellen Desktop seinen Marker.
- **Der Stapel-Property-Test fand einen vierten Kernfehler** (P1v8-N4, Niedrig):
  `update_settings` bekommt keinen Zeitstempel. Nach mehr als 2,5 s ohne Ereignis gelten die Echos
  der Effekte eines Reloads als Ereignisse der Fenster selbst.
- **Alle regulären Property-Tests sind in meinen Läufen mit je 200 000 Fällen grün**
  (`random_sessions_*`, `rv3_random_sessions_ext_*`, `rv4_random_sessions_ext_*`, Stapel-Tests).
  Dazu kommen 40 Läufe zu 300 000 bis 600 000 Fällen für die Suche (Zahlen unten).

Rechnerisch **8.72 ≈ 8.7**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.5 | Keine Regression durch die geprüften Commits (8 × 200 000 Fälle grün, Stapel-Gruppen eingeschlossen). Abzüge für vier ältere, seltene Kernfehler, die erst lange Läufe zeigen: P1v8-N1 (Neustart übernimmt ein von der Anwendung verstecktes Fenster als von Tessera versteckt), P1v8-N2 (`manage` mit veralteter Vordergrund-Info), P1v8-N3 (Parken verliert den Marker eines versteckten maximierten Stapelfensters), P1v8-N4 (Reload ohne Zeitstempel). Alle setzen eine ungewöhnliche Abfolge voraus und lassen sich vom Nutzer beheben. |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.8 | Unverändert. Stapel-Gruppen sind neu (Phase 13); weiter fehlen die in Versuch 6 genannten komorebi-Befehle. |
| Testqualität & Abdeckung | 15 % | 8.7 | Das Gerüst findet echte Fehler (N1 bis N3 aus Zufallssitzungen). Die Reviewer-Tests aus Versuch 7 sind übernommen (`tests_rv7.rs`). Abzüge: T-5 (`Effect::Maximize` unsichtbarer Fenster weicht vom Daemon ab und erzeugt den Fall (b)). Ein echter Fall ist per Ausschluss stillgelegt statt geführt (`8144c6c`, P13v2-N3). Das Orakel „maximiert füllt den Monitor“ trifft selten (rund 1 Fall auf 1–3 Mio.); in der Nachtgröße fällt so etwas nur zufällig auf. |
| Performance / geringe Last | 10 % | 9.0 | Kern unverändert bis auf `stack_group_container` (eine Bedingung mehr). |
| Codequalität | 10 % | 8.8 | Unverändert. Die Ursachen von N1 bis N3 liegen an Stellen, die Zustand nur im Speicher halten (`app_hidden`, Vordergrund-Info, Marker beim Parken); N4 an einer öffentlichen Methode, die als einzige den Zeitstempel nicht übernimmt. |
| Dokumentation | 10 % | 9.0 | D-4 behoben; die Modul-Doku beschreibt Zeigen, Freigabe und das sofortige Ändern der Platzierung. `Effect::Maximize` sagt nicht, was mit einem versteckten Fenster geschehen soll (T-5). |

Rechnung: 0.35·8.5 + 0.20·8.8 + 0.15·8.7 + 0.10·9.0 + 0.10·8.8 + 0.10·9.0
= 2.975 + 1.760 + 1.305 + 0.900 + 0.880 + 0.900 = **8.72 ≈ 8.7**

## Status der Befunde aus Versuch 7
| ID | Status | Nachweis |
|---|---|---|
| D-4 (Niedrig) | **behoben** | `crates/core/src/wm/mod.rs:51-56`; passt zu `event.rs:134-141` und `Platform::release_hidden`. |
| `check_invariants` nur in Tests | **unverändert** | nicht Gegenstand. |

## Die zwei offenen Property-Test-Fälle
**(a) Daemon-Simulation `random_desktop_sessions_hide`:** Das ist ein Befund der Phase 3,
eingestuft als P3v6-N2 (`phase-3-attempt-6.md`).

**(b) `rv4_random_sessions_ext_hide`, „maximized window … was moved into a tile“:**
- Wieder erzeugt nach 493 502 Fällen (8 × 600 000, Modus `hide`, ohne `RV4_DELAYS`). Minimalfall:
  `[Spawn(10), Spawn(0), Spawn(7), cycle-move-workspace-to-monitor next, Restart, toggle-pause, Monitors(1), toggle-maximize, toggle-sticky, Restart]`.
- Ablauf:
  - Während der Pause und nach dem Monitorwechsel liegt der fokussierte Arbeitsbereich mit dem
    Fenster von `app7` im Modell vorne, auf dem Bildschirm ist das Fenster aber versteckt
    (`SW_HIDE`).
  - `toggle-maximize` schickt `Effect::Maximize`. Das Gerüst maximiert das unsichtbare Fenster
    (`tests.rs:346-366`); `WinPlatform::apply` ignoriert `Maximize` für unsichtbare Fenster
    (`win/platform.rs:681-682`).
  - `toggle-sticky` stellt ein `Unmaximize` zurück, der Neustart vergisst es, und das Fenster kommt
    maximiert in seinem Sticky-Rahmen zurück.
- Gegenprobe: Ignoriert das Gerüst `Maximize` für unsichtbare Fenster wie der Daemon (vorübergehend
  im Worktree, nur in `tests.rs`, per Schalter `REVIEW_DAEMON_MAXIMIZE`), ist der Minimalfall grün
  (`p1v8_t5_open_case_b_harness_maximizes_a_hidden_window`).
- Weitere Suche mit diesem Schalter: 8 × 600 000 Fälle je Modus. Dabei fielen vier Fälle desselben
  Orakels auf, die **ohne** den Schalter ebenso rot sind (P1v8-N2 dreimal, P1v8-N3 einmal).
- Welcher Fall der ursprüngliche einmalige Fehlschlag war, lässt sich nicht mehr feststellen.
  P1v8-N2 ist mit drei von fünf Funden der häufigste.

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `28e2418`; Windows 11, `cargo +1.97.0`, 24
  logische Kerne. Freier Platz auf F: 102 GB.
- **Diffs gelesen:** `git show 73102ad` (Kern: `rules.rs`, `wm/mod.rs`, `tests_rv7.rs`),
  `git show 3a6c1ce` und `8144c6c` (Kern); `park`/`unpark` (`events.rs:558-638`), `cmd_manage`
  (`commands.rs:1231-1255`), `hidden_windows` (`mod.rs:453-455`), `restore_session`
  (`session.rs:151-200`), `Manager::start` und die Pflege der Wiederherstellungsliste
  (`manager.rs:494-520`, `:936-960`).
- `cargo +1.97.0 clippy -p tessera-core … --all-targets --locked -- -D warnings` sauber; `cargo fmt --all -- --check` sauber.
- `cargo +1.97.0 test -p tessera-core --release` → 322 bestanden, 0 fehlgeschlagen, 1 ignoriert (`rv3_perf`).
- **Property-Tests** (Release):
  - `PROPTEST_CASES=200000`: `random_sessions_*`, `rv3_random_sessions_ext_*`,
    `rv4_random_sessions_ext_*` und `stack_group_random_sessions_*` grün (8 Tests, 145 s);
  - `layered_rules_with_coverage_follow_the_oracle` mit 20 000 Fällen grün (2 s).
- **Suche nach (b)** (Testbinärdatei direkt, mehrere Prozesse mit verschiedenen Seeds):
  - `rv4_random_sessions_ext_hide`, 8 × 600 000: 1 rot (Fall b), 7 grün;
  - mit `REVIEW_DAEMON_MAXIMIZE`: `_hide` 8 × 600 000 (2 rot: P1v8-N2) und `_minimize`
    8 × 600 000 (2 rot: P1v8-N2, P1v8-N3);
  - Stapel-Tests mit Neustart nach Verzögerungen (Ausschluss von `8144c6c` abgeschaltet):
    `_minimize` 20 000 + 400 000 grün, 8 × 300 000 mit 7 Fehlschlägen (P1v8-N1); `_hide`
    20 000 grün, 8 × 300 000 mit 2 Fehlschlägen (P1v8-N4; ohne Verzögerung, also auch im
    regulären Test möglich).
- **Eigene Tests:** `review-tests/phase-1-attempt-8.rs`, für den Lauf per `include!` am Ende von
  `tests.rs` eingebunden:
  - rot wie erwartet: `p1v8_bug_n1_…`, `p1v8_bug_n2_…`, `p1v8_bug_n3_…`, `p1v8_bug_n4_…`
    (nur mit Leerlauf), `p1v8_t5_…`;
  - grün: `p1v8_ok_without_restart_the_window_is_released`,
    `p1v8_ok_unstack_while_maximized_without_round_trip`, `p1v8_obs_open_case_b_step_by_step`.
- **Aufräumen:** Alle vorübergehenden Änderungen (`include!`, Schalter in `tests.rs` und
  `tests_stack.rs`, von proptest angelegte Regressionsdateien) sind entfernt; `cargo clean` am
  Ende.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P1v8-N1 – Neustart übernimmt ein Fenster, das seine Anwendung versteckt hat, als von Tessera versteckt**
- Fundstelle: `crates/core/src/wm/mod.rs:302-305` (`app_hidden` nur im Speicher),
  `:453-455` (`hidden_windows` listet es weiter); `crates/core/src/wm/session.rs:151-200`
  (`restore_session` übernimmt es); `crates/daemon/src/manager.rs:504-520` (bleibt versteckt,
  weil `kept_hidden`).
- **BESTÄTIGT** (`p1v8_bug_n1_restart_adopts_a_window_its_application_hid`, Modus `minimize`):
  1. `send-to-scratchpad`: Tessera minimiert das Fenster, das Echo steht aus.
  2. Der Nutzer stellt es aus der Taskleiste wieder her, die Anwendung versteckt es (Tray).
  3. Die alte Instanz: verwaltet, `app_hidden`, in `hidden_windows()` und in der Sitzung. Das
     Fenster ist unsichtbar und nicht minimiert.
  4. Neustart: Die neue Instanz verwaltet es als von Tessera verstecktes Scratchpad-Fenster.
     `toggle-scratchpad` will es zeigen, der Executor zeigt ein unsichtbares, per Minimieren
     verstecktes Fenster aber nicht. Der Kern hält es für sichtbar (im Fall einer Kachel bleibt
     eine Lücke), bis die Anwendung es selbst zeigt.
- Häufigkeit: in Zufallssitzungen mit Verzögerungen etwa 1 auf 15 000 bis 290 000 Fälle. Real
  braucht es ein Wiederherstellen innerhalb der Echo-Laufzeit, ein Verstecken durch die Anwendung
  und einen Neustart in diesem Zustand.
- Fix (eine der Möglichkeiten):
  - `app_hidden` mit der Sitzung speichern und nach `restore_session` wieder setzen, sodass
    `release_app_hidden` das Fenster freigibt, sobald es ins Bild käme;
  - oder beim Übernehmen ein Fenster, das per Minimieren versteckt war, jetzt aber unsichtbar und
    nicht minimiert ist, nicht als von Tessera versteckt übernehmen (wie `adopt_released_minimized`
    für den Fall „unsichtbar und minimiert“).

  Danach den Ausschluss in `tests_stack.rs:842-847` entfernen.

**P1v8-N2 – `manage` eines maximierten, nicht verwalteten Fensters lässt es maximiert in Kachelgröße**
- Fundstelle: `crates/core/src/wm/commands.rs:1231-1249` (`cmd_manage` nimmt
  `self.foreground`, die Info des letzten `WindowFocused`). `crates/daemon/src/manager.rs:1110-1126`
  meldet Zustandswechsel (`LocationChanged`) nur für verwaltete Fenster.
- **BESTÄTIGT** (`p1v8_bug_n2_managed_again_while_maximized`, dreimal unabhängig gefunden):
  - Ein Fenster wird mit `unmanage` freigegeben, der Nutzer klickt es an und maximiert es über die
    Titelleiste, dann `manage`.
  - Der Kern kennt nur „nicht maximiert“ und schiebt das Fenster in eine Kachel (`Position`), ohne
    es zu entmaximieren. Unter Windows ändert `SetWindowPos` dann nur den maximierten Rahmen.
  - Die nächste Meldung (maximiert) setzt den Marker: Das Fenster bleibt maximiert in Kachelgröße,
    ohne Rahmen zum Ziehen, bis der Nutzer es wiederherstellt.
  - Dieselbe veraltete Info steckt auch in der Prüfung „minimized or hidden“ von `cmd_manage`.
- Fix: vor `manage` die Vordergrund-Info frisch lesen. Zum Beispiel schickt der Manager vor
  Befehlen, die auf das Vordergrundfenster wirken, ein `WindowFocused` mit
  `platform.window_info(fg)`, oder er meldet Zustandswechsel des nicht verwalteten
  Vordergrundfensters. Alternativ behandelt `try_manage` ein gemeldet maximiertes Fenster wie
  eines, das maximiert öffnet.

**P1v8-N3 – Parken verliert den Marker eines versteckten, maximierten Stapelfensters**
- Fundstelle: `crates/core/src/wm/events.rs:558-579` (`park` → `detach` entfernt `ws.maximized`),
  `:626-638` (`unpark` stellt ihn nicht wieder her); `crates/core/src/model.rs:475-476`.
- **BESTÄTIGT** (`p1v8_bug_n3_unstack_after_a_desktop_trip_while_maximized`, Modus `minimize`):
  - Ein nativ maximiertes Fenster kommt hinter ein neues in seinen Stapel (`append`; mit
    Stapel-Gruppen ebenso) und wird von Tessera minimiert, bleibt aber „maximiert“
    (`WPF_RESTORETOMAXIMIZED`).
  - Es wird auf einen anderen Desktop verschoben und kommt zurück: Der Marker ist weg. Minimierte
    Fenster melden im Daemon `IsZoomed` = false, `sync_maximized` kann ihn also nicht
    wiederfinden.
  - `unstack` gibt ihm eine eigene Kachel: `Position`, dann `Show`. Windows stellt es maximiert
    wieder her, die zurückgestellte Position folgt, und es bleibt maximiert in Kachelgröße.
  - Ohne die Desktop-Reise bleibt der Marker, und der Fall ist grün
    (`p1v8_ok_unstack_while_maximized_without_round_trip`).
- Verwandt mit RV5-1/RV6-1, dort auf anderen Wegen behoben.
- Fix: den Marker beim Parken im `ParkSnapshot` bzw. in `parked` merken und beim Zurückkehren
  wieder setzen. Kein `Unmaximize` beim Parken: Ein sichtbares Fenster auf dem anderen Desktop
  bliebe sonst nicht maximiert.

**P1v8-N4 – Ein Reload nach Leerlauf hält Tesseras eigene Echos für Ereignisse der Fenster**
- Fundstelle: `crates/core/src/wm/mod.rs:518` (`update_settings` ohne `now_ms`, anders als
  `handle_event` `:597`, `execute` `:606` und `activate_window` `:503`), `:802` (Ablauf
  `now_ms + PENDING_TTL_MS`, 2,5 s); Aufrufer `crates/daemon/src/manager.rs:463`, `:1461`.
- **BESTÄTIGT** (`p1v8_bug_n4_reload_after_idle_takes_its_own_show_for_the_window`; im
  Stapel-Property-Test zweimal in 8 × 300 000 Fällen, Modus `hide`, Orakel „after Reload: the
  stack relation … changed“):
  - Ein Reload entfernt den mit `new-workspace` angelegten, leeren Arbeitsbereich und zeigt
    wieder den vorigen. Die Erwartung zu Tesseras `Show` läuft ab der Zeit des letzten Ereignisses.
  - Lagen mehr als 2,5 s ohne Ereignis dazwischen, gilt das Echo als „Fenster zeigt sich selbst“.
    `enforce_rules` verschiebt dann ein Fenster mit `enforce = "always"` aus seinem Stapel.
  - Ohne Leerlauf ist derselbe Ablauf grün. Die Doku zählt einen Reload ausdrücklich zu den
    Vorgängen, die nichts platzieren.
- Vermutet, nicht konstruiert: Verbirgt ein Reload nach Leerlauf ein Fenster, gilt das Echo
  entsprechend als Verstecken durch die Anwendung (Freigabe im Modus `hide`).
- Fix: `update_settings(settings, now_ms)` wie die übrigen Einstiege; der Manager übergibt
  `self.now()`.

**T-5 – Das Testgerüst maximiert unsichtbare Fenster (Ursache von Fall b)**
- Fundstelle: `crates/core/src/wm/tests.rs:346-366` gegenüber
  `crates/daemon/src/win/platform.rs:681-682`.
- Das Gerüst setzt `maximized` und den Monitor-Rahmen auch für ein mit `SW_HIDE` verstecktes
  Fenster. Der Daemon verwirft `Maximize` dann. Im Modus `minimize` ist es umgekehrt: Der Daemon
  führt `SW_MAXIMIZE` auf einem von Tessera minimierten (sichtbaren) Fenster aus und holt es damit
  auf den Bildschirm, das Gerüst lässt es minimiert.
- Auslöser im Kern: `toggle-maximize` während einer Pause für ein Fenster, das im Modell vorne,
  auf dem Bildschirm aber versteckt ist (`commands.rs:1180-1196`). Das ist selten, und nach der
  Pause gleicht der Kern ab; kein eigener Befund.
- Fix: das Gerüst dem Daemon angleichen (unsichtbar: nichts; minimiert: wiederherstellen und
  maximieren) und in der Doku von `Effect::Maximize` (`event.rs:129-130`) festhalten, was für
  versteckte Fenster gilt.

## Nur unter echtem Windows prüfbar
- P1v8-N2: ob `SetWindowPos` auf einem maximierten Fenster bei allen Anwendungen nur den
  maximierten Rahmen ändert (manche Anwendungen verlassen dabei die Maximierung selbst).
- P1v8-N3: ob die Task-Ansicht minimierte Fenster auf einen anderen Desktop verschieben lässt und
  wie die Anwendung beim Zurückkehren meldet.
- P1v8-N1: wie schnell Tesseras Minimieren-Echo eintrifft, also wie groß das Fenster für den
  Wettlauf in der Praxis ist.

## Begründung der Note
Die geprüften Commits sind im Kern sauber: D-4 ist erledigt, die Stapel-Gruppen verschlechtern nichts,
alle Property-Tests sind mit je 200 000 Fällen grün. Die Suche nach den offenen Fällen zeigt zweierlei.
Fall (b) ist ein Artefakt des Gerüsts (T-5). Daneben findet das Gerüst vier echte, seltene Kernfehler
(P1v8-N1 bis N4), die älter sind als die geprüften Commits; einen davon hatte `8144c6c` nur
ausgeschlossen. Sie sind niedrig, weil sie ungewöhnliche Abfolgen brauchen und der Nutzer sie mit einem
Befehl behebt. Sie kosten aber bei Korrektheit und Testqualität.

Rechnerisch **8.72 ≈ 8.7**. **BESTANDEN.**

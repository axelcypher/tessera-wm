# Review Phase 3 – Windows-Daemon (Versuch 4, Nachtrags-Review)
**Note: 8.7 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft wird `c8e6f7d` („Daemon: close open low findings of phase 3 (R3-1 case 5, R3-3, R3-5)“)
auf `dev` (Stand `ee82d69`), dazu die Daemon-seitige Ausführung der Kernänderungen aus `4bcea24`
(Phase 1: `unmaximize_before_move`, `floating_target_rect`, geparkte Fenster in Session und
Blueprints). Die Kernlogik von `4bcea24` prüft ein anderer Reviewer. Kriterien, Gewichte und
Format sind die von Versuch 3.

Was gut ist:
- **R3-1, Teilfall 5, ist für Fenster außerhalb der Kachelung behoben.** Bei `LocationChanged`
  eines verwalteten, nicht gekachelten Fensters ruft der Manager `moved_elsewhere`
  (`manager.rs:1097-1101`). Die Plattform verwirft das Ziel, wenn der Rahmen abweicht und das
  Fenster weder minimiert noch maximiert ist (`win/platform.rs:807-818`). Der Executor-Spiegel der
  Simulation tut dasselbe (`sim.rs` `moved_elsewhere`). Der Regressionstest war vor dem Fix rot.
  Mein Test bestätigt den Fall auch nach dem Verschieben des Arbeitsbereichs auf einen anderen
  Monitor, in beiden Hiding-Modi.
- **R3-3, Fall 3, ist behoben.** Der Kern prüft `self_hidden` vor dem aktuellen Modus
  (`core/src/wm/events.rs:390-397`). Die Simulation entschuldigt den Fall nicht mehr (`sim.rs`,
  `user_min` nur noch im Minimize-Modus). Fall 4 ist als „vereinfacht, nicht ununterscheidbar“
  dokumentiert, so wie es Versuch 3 als Mindestlösung vorgeschlagen hatte.
- **R3-5 ist behoben.** `set_hotkeys` registriert Basis-Bindungen, deren Kombination gerade
  durchgereicht wird, erst in `end_pass_through` (`win/ui.rs:450-490`, `still_passing`). Die
  Logik ist richtig, auch bei zwei `set_hotkeys` innerhalb der 60 ms und bei einem Timer, der
  schon abgelaufen ist (siehe „Prüfung von R3-5“).
- **`4bcea24` im Daemon:** Der Executor setzt `Effect::Unmaximize` vor `Effect::Position` richtig
  um (sichtbar: Restore und erneute Zielposition in der Warteschlange, dahinter die neue Position;
  versteckt: `deferred_unmaximize` bis zum Zeigen). Geparkte Fenster einer Session werden beim
  Start über `window_info` (mit `cloaked`) an `restore_session` übergeben und nicht zusätzlich
  adoptiert (`manager.rs:449-488`).

Neu gefunden habe ich **einen niedrigen Befund** (BESTÄTIGT) und eine Beobachtung:
- **P3v4-N1:** Fenster eines Arbeitsbereichs **ohne Kachelung** sind `Location::Tiled` und
  bekommen kein `moved_elsewhere`. Ein solches Fenster, das seine Anwendung oder `Win+Pfeil`
  verschoben hat, springt beim Wiederherstellen auf seine alte Kachel (nach `toggle-tiling`) bzw.
  auf den zentrierten Rahmen (nach einem Monitorwechsel des Arbeitsbereichs) zurück. Das ist die
  Fehlerklasse von R3-1 in einer Nische.

Die Property-Tests der Simulation sind mit je **25 000 Fällen** (wie im nächtlichen Lauf) in beiden
Hiding-Modi grün; R3-3 Fall 3 wird dabei nicht mehr entschuldigt. Clippy und die Daemon-Suite sind
sauber.

Die gewichtete Rechnung ergibt **8.7**. Die Phase bleibt bestanden.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.7 | R3-1 Teilfall 5, R3-3 Fall 3 und R3-5 sind behoben und belegt; die Kernänderungen aus `4bcea24` werden vom Executor richtig umgesetzt. Die Simulation ist mit 2 × 25 000 Fällen grün. Abzug: P3v4-N1 (dieselbe Fehlerklasse wie R3-1 bei Arbeitsbereichen ohne Kachelung, bestätigt). Kleinere Restrisiken: `moved_elsewhere` kann das Ziel bei einem veralteten `LocationChanged` vor dem eigenen asynchronen Move verwerfen; die Folge ist nur, dass ein späteres Wiederherstellen das Fenster dort lässt, wo Windows es hinlegt. |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.7 | Unverändert. Pass-through am Ende eines Oneshot-Modus ist jetzt robust. Weiter fehlt der Hiding-Modus Cloak (dokumentiert). |
| Testqualität & Abdeckung | 15 % | 8.6 | Ein neuer Simulationstest für R3-1 Teilfall 5 (war rot ohne Fix), der Spiegel `moved_elsewhere` in der Simulation, die Simulation verlangt jetzt das korrekte Verhalten für R3-3 Fall 3, ein Unit-Test für `still_passing`. Lücken: keine Variante mit Arbeitsbereich ohne Kachelung (P3v4-N1 bleibt unentdeckt, weil das Geometrie-Orakel solche Fenster nicht prüft); `set_hotkeys`/`end_pass_through` selbst nur unter Windows testbar; weiterhin kein Integrationstest des echten Executors (R3-7). |
| Performance / geringe Last | 10 % | 8.9 | `moved_elsewhere` kostet pro `LocationChanged` eines nicht gekachelten, verwalteten Fensters `IsIconic`, `IsZoomed` und `DwmGetWindowAttribute`, nur wenn ein Ziel bekannt ist; Ziehen des Nutzers ist ausgenommen (`moving`). Vernachlässigbar. |
| Codequalität | 10 % | 8.6 | Die Fixes sind klein und an der richtigen Stelle; `still_passing` ist als reine Funktion herausgelöst. Abzüge wie in Versuch 3: Der Executor-Zustand liegt in vielen Maps, ein weiteres „wer verwirft `targets`?“ kommt hinzu; die Bedingung „nicht `Tiled`“ in `manager.rs:1097` setzt „vom Kern gehalten“ mit „gekachelt“ gleich (P3v4-N1). Fehlgeschlagene späte Registrierungen in `end_pass_through` landen nur im Log (`win/ui.rs:584`), nicht in der Fehlerliste von `set_hotkeys`. |
| Dokumentation | 10 % | 8.8 | `daemon.md:95-96` und die Trait-Doku (`platform.rs:140-156`) beschreiben die Änderung genau und richtig eingeschränkt („floating, sticky, in the scratchpad“). Die akzeptierten Grenzen in `sim.rs` sind ehrlicher formuliert (R3-3). Rest: Arbeitsbereiche ohne Kachelung sind nicht erwähnt. |

Rechnung: 0.35·8.7 + 0.20·8.7 + 0.15·8.6 + 0.10·8.9 + 0.10·8.6 + 0.10·8.8
= 3.045 + 1.740 + 1.290 + 0.890 + 0.860 + 0.880 = **8.705 ≈ 8.7**

## Status der Befunde aus Versuch 3
| Befund | Status | Beleg |
|---|---|---|
| R3-1 Wiederherstellen verschiebt nicht verwaltete Fenster | **behoben** (Fälle 1–4 in `1c51084`, Fall 5 in `c8e6f7d`); Rest P3v4-N1 | `manager.rs:1097-1101`, `win/platform.rs:807-818`; Tests `tests_rv3_3::floating_window_moved_without_a_drag_stays_where_it_is_after_a_restore`, `review_p3v3_restored_unmanaged_window_jumps_back_to_its_old_tile_bug` (grün); eigener `review_p3v4_floating_window_moved_by_its_application_stays_after_a_restore` (grün). |
| R3-2 Property-Test im Hide-Modus rot | **behoben** (`83561b7`, `0e3312c`; nicht Gegenstand dieses Commits) | `random_desktop_sessions_{hide,minimize}` mit je 25 000 Fällen grün (Release, 1 711 s). |
| R3-3 Zwei akzeptierte Wettläufe sind unterscheidbar | **Fall 3 behoben, Fall 4 dokumentiert** | `core/src/wm/events.rs:390-397` (`minimized_by_tessera` aus `self_hidden`); `sim.rs:88-96` (Doku), `user_min` nur im Minimize-Modus; Fall 4 als „Simplified, not indistinguishable“ beschrieben. |
| R3-4 Wettlauf Mover-Thread / neue Position | **unverändert offen** (dokumentiert, `daemon.md:89-92`) | — |
| R3-5 Oneshot-Ende registriert den Basissatz sofort | **behoben** | `win/ui.rs:450-490` (`still_passing`, `PASSING` übernimmt die zurückgestellten Indizes), `end_pass_through` `:572-588`; Unit-Test `bindings_of_a_key_being_passed_through_wait`. |
| R3-6 Doku-Reste | **behoben** (`350e165`) | `daemon.md:93-96`, `platform.rs:140-144`. |
| R3-7 Testlücken (kein Integrationstest des echten Executors) | **offen** | eingeräumt in `docs/reviews/README.md`. |

## Prüfung von R3-5
- Reihenfolge im Manager: erst `pass_through`, dann `set_hotkeys` (`manager.rs` `on_hotkey`).
  Beide laufen über die UI-Befehlsschlange in dieser Reihenfolge; der 60-ms-Timer läuft also, wenn
  `set_hotkeys` die Indizes übernimmt.
- `set_hotkeys` übersetzt die alten `PASSING`-Indizes über den alten Satz in Kombinationen und
  sucht sie im neuen Satz; zurückgestellte Indizes landen wieder in `PASSING`. Ein zweites
  `set_hotkeys` innerhalb der 60 ms reicht sie korrekt weiter; ein schon abgelaufener Timer hat
  `PASSING` geleert, dann wird sofort registriert.
- Die Abmeldung aller alten IDs trifft für zurückgestellte IDs ein nicht registriertes Ziel; das
  ist harmlos.
- Rest (ohne Befund): Scheitert die späte Registrierung (eine andere Anwendung hat die Kombination
  in den 60 ms belegt), erscheint das nur als Warnung im Log, nicht in den Fehlern, die
  `set_hotkeys` dem Manager meldet.

## Daemon-seitige Ausführung von `4bcea24`
- **`unmaximize_before_move`:** Der Kern schickt `Unmaximize` vor `Position`. Sichtbar maximiert:
  `unmaximize_now` stellt asynchron wieder her und reiht das alte Ziel dahinter ein; `position`
  ersetzt das Ziel und reiht die neue Position ein (`win/platform.rs:369-397`, `:240-274`). Die
  Reihenfolge in der Warteschlange des Fensters ist Restore → altes Ziel → neues Ziel, das Ergebnis
  ist das neue Ziel. Versteckt: `deferred_unmaximize`, ausgeführt in `show`.
- **`floating_target_rect`:** reine Kernlogik; im Daemon entfällt nur die `Position`. Kein
  Daemon-Code betroffen.
- **Geparkte Fenster in Session/Blueprints:** Der Start übergibt alle Fenster der Session über
  `window_info` (mit `cloaked`) an `restore_session` (`manager.rs:449-457`); die anschließende
  Adoption überspringt verwaltete und gecloakte Fenster (`:476-488`). Passt.
- **Beobachtung (vermutet, ohne Befund):** Für ein im Minimize-Modus verstecktes, nativ
  maximiertes Fenster entscheidet `unmaximize_now` beim Zeigen synchron nach `IsIconic`
  (`win/platform.rs:379-382`): Das gepostete Restore ist noch nicht gelaufen, also geht ein
  `RestoreToNormal` an den Style-Worker. Bearbeitet die Anwendung das Restore vor dem Worker, ist
  das Fenster schon maximiert wiederhergestellt und `restore_to_normal` tut nichts
  (`win/worker.rs:407-426`). Seit RV5-1 schickt der Kern `Unmaximize` auch für versteckte Fenster,
  der Pfad wird also häufiger genutzt. Die Simulation bildet genau diese Reihenfolge ab (Restore
  vor `RestoreToNormal` in der Warteschlange des Fensters) und meldet im Property-Test keinen
  Fehler; ob der Kern das danach wieder einfängt, prüft der Phase-1-Reviewer. Unter Windows nicht
  geprüft.

## Ausgeführte Prüfungen
- **Basis:** Worktree mit `git reset --hard dev` auf `ee82d69`. Gelesen: `git show c8e6f7d`
  vollständig, aus `4bcea24` die Kern-Diffs, soweit sie Effekte an den Daemon ändern, und im
  Daemon `manager.rs` (Start, `on_raw`, `on_hotkey`), `win/platform.rs` (`position`, `show`,
  `hide`, `unmaximize*`, `window_restored`, `moved_*`), `win/ui.rs` (Hotkeys, Pass-through),
  `win/worker.rs` (`restore_to_normal`), `sim.rs` (Spiegel, Orakel, akzeptierte Grenzen).
- **Tests:** `cargo +1.97.0 test -p tessera-daemon` (Debug) → Lib 207 bestanden, 2 ignoriert,
  Integrationstests 11 + 6 + 10 + 9 bestanden (eigene Tests dieser Runde ausgefiltert).
- **Property-Tests:** `PROPTEST_CASES=25000 cargo +1.97.0 test -p tessera-daemon --release --lib random_desktop_sessions` → beide bestanden (1 711 s), keine Datei in `proptest-regressions/`.
- **Eigene Tests:** `review-tests/phase-3-attempt-4.rs`, für den Lauf als
  `crates/daemon/src/manager/review_p3v4.rs` in `sim.rs` eingehängt (nutzt Executor-Spiegel, Mover,
  Style-Queue und alle Orakel):
  - grün: `review_p3v4_floating_window_moved_by_its_application_stays_after_a_restore`
    (Floating-Fenster nach Monitorwechsel des Arbeitsbereichs, beide Modi);
  - rot (P3v4-N1): `review_p3v4_window_of_a_workspace_whose_tiling_was_switched_off_jumps_back_to_its_tile_bug`
    (Kachel (960,0), von der Anwendung nach (1110,60) verschoben, nach Minimieren und
    Wiederherstellen wieder (960,0)) und
    `review_p3v4_window_of_a_workspace_without_tiling_jumps_back_after_a_restore_bug`
    (zentriert bei (2580,320), verschoben nach (2730,380), danach wieder (2580,320)).
- **Clippy:** `cargo +1.97.0 clippy -p tessera-daemon -p tessera-config -p tessera-core -p tessera-settings --all-targets --locked -- -D warnings` (Ziel `x86_64-pc-windows-msvc`, also mit dem Windows-Code) → sauber, auch mit den eingehängten Review-Tests; `cargo fmt --all -- --check` sauber (ohne die temporären Dateien).
- **Aufräumen:** eingehängtes Testmodul und Einhängezeilen entfernt, `sim.rs` zurückgesetzt.

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P3v4-N1 – Fenster eines Arbeitsbereichs ohne Kachelung springen beim Wiederherstellen zurück**
- **Fundstelle:** `crates/daemon/src/manager.rs:1097` (`moved_elsewhere` nur, wenn
  `locate(w)` nicht `Location::Tiled` ist). Fenster eines Arbeitsbereichs mit `tiling = false`
  liegen in Containern, sind also `Tiled`, werden vom Kern aber nicht an einem Rahmen gehalten
  („keep their place“, `core/src/wm/mod.rs:1482-1496`). Das Ziel in `targets` stammt von der
  letzten Kachel vor `toggle-tiling` oder von der Zentrierung nach einem Monitorwechsel.
- **BESTÄTIGT** im Executor-Spiegel, in beiden Hiding-Modi (Tests oben).
- **Szenario:** Arbeitsbereich mit `toggle-tiling` auf frei schaltbar, ein Fenster per
  `Win+Pfeil` (Aero Snap, kein MoveSize-Ereignis) oder von der Anwendung verschoben, minimiert,
  aus der Taskleiste geholt → es liegt wieder auf seiner alten Kachel. Gerade auf einem
  Arbeitsbereich ohne Kachelung ist `Win+Pfeil` naheliegend. Ziehen mit der Maus ist nicht
  betroffen (`moved_by_user`).
- **Fix:** Die Bedingung auf „vom Kern an einem Rahmen gehalten“ ändern, also auch `Tiled` auf
  einem Arbeitsbereich mit `tiling = false` (oder `targets` bei `toggle-tiling`/`retile` ohne
  Kachelung verwerfen); das Geometrie-Orakel der Simulation um „nicht angeordnete Fenster bleiben
  nach Restore, wo sie sind“ ergänzen.

## Was für eine höhere Note nötig wäre
1. P3v4-N1 beheben und die Variante „Arbeitsbereich ohne Kachelung“ in die Simulationstests
   aufnehmen.
2. Integrationstest des echten Executors auf dem Windows-Runner (R3-7), auch für
   `set_hotkeys`/`end_pass_through` und `unmaximize_now` eines minimiert versteckten Fensters.
3. Mittelfristig den Executor-Zustand bündeln (ein Zustandsobjekt pro Fenster).

## Begründung der Note
Der Commit schließt die offenen niedrigen Befunde aus Versuch 3 sauber und mit Tests, die
Simulation entschuldigt einen Fall weniger, und die Daemon-Seite der Phase-1-Korrekturen passt.
Gegen eine höhere Note stehen der bestätigte Rest P3v4-N1 (gleiche Fehlerklasse wie R3-1, in einer
Nische) und die unverändert fehlende Prüfung des echten Executors unter Windows.

Die gewichtete Rechnung ergibt **8.705 ≈ 8.7**, über der Schwelle von 8.5. Die Phase bleibt
bestanden.

## Was nur unter echtem Windows prüfbar ist
- R3-5 an echten Tasten: ob die injizierte Taste die Anwendung erreicht, bevor der Basissatz nach
  60 ms registriert wird.
- `moved_elsewhere` mit Aero Snap (`Win+Pfeil`) und mit Anwendungen, die ihre Fenster selbst
  bewegen; Fenster mit Mindestgrößen oder Rasterung (Terminals), bei denen der Rahmen nie genau
  dem Ziel entspricht.
- Die Reihenfolge von Restore und `RestoreToNormal` bei minimiert versteckten, nativ maximierten
  Fenstern (Beobachtung oben).

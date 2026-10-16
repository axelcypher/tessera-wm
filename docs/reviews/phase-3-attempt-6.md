# Review Phase 3 – Windows-Daemon (Versuch 6, Nachprüfung)
**Note: 8.8 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Geprüft werden die Daemon-Teile von `73102ad` (P3v5-N1: sofortiges `RestoreToNormal` für minimiert
versteckte Fenster, zweites `SW_SHOWNOACTIVATE` nur noch, wenn die Platzierung „maximiert“ sagt)
und der Stapel-Gruppen-Korrektur `3a6c1ce` (Gruppen in der Simulation). Dazu kommt der offene
Fall (a) aus `docs/reviews/README.md`: In der Daemon-Simulation im Modus `hide` verwirft ein
veraltetes `LocationChanged` über `moved_elsewhere` das neue Ziel. Stand `28e2418`. Kriterien,
Gewichte und Format sind die von Versuch 5. Am Produktcode habe ich nichts geändert.

Ergebnis:
- **P3v5-N1 ist behoben.** `unmaximize` ändert bei einem von Tessera minimierten Fenster sofort die
  Platzierung (`win/platform.rs:387-397`). Ein späteres Zeigen schickt das zweite
  `SW_SHOWNOACTIVATE` nur, solange die Platzierung noch „maximiert“ sagt (`:414-424`,
  `restores_maximized` `:125-135`). Der übernommene Test prüft, dass das Fenster auf dem Rückweg nie
  maximiert ist (`tests_p3v5.rs:110`).
- **Neu, vermutet: ein Wettlauf, den dieser Fix öffnet** (P3v6-N1, Niedrig). Der Stil-Thread prüft
  `IsIconic` und wartet dann in `responsive` auf das Fenster. Folgt das Zeigen dem Entmaximieren
  unmittelbar, kann er das gerade gezeigte Fenster wieder minimieren. Die Simulation bildet
  `RestoreToNormal` als einen Schritt ab und kann das nicht finden.
- **Fall (a) ist ein echter Fehler** (P3v6-N2, Niedrig). Der Minimalfall der Datei
  `review-tests/open-random-desktop-sessions-hide.txt` ist auf `28e2418` weiterhin rot. Mein
  zweiter Test zeigt den Mechanismus ohne simulierten internen Fehler: Das `LocationChanged` einer
  früheren Bewegung *durch Tessera* löscht das Ziel der nächsten. Ein Korrekturvorschlag, der
  R3-1 Teilfall 5 (Win+Pfeil) nicht wieder öffnet, steht beim Befund.
- **Simulation:** 5 000 Fälle je Modus grün (mit den neuen Gruppenregeln). Alle Daemon-Tests sind
  in Debug grün. In Release schlägt ein Policy-Test fehl, der nur in Debug funktionieren kann
  (P3v6-N3, Niedrig).

Rechnerisch **8.76 ≈ 8.8**.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.7 | P3v5-N1 an der richtigen Stelle behoben: Die Platzierung ändert sich, solange das Fenster minimiert ist, und die Markierung bleibt als Rückfall für nicht antwortende Anwendungen. Simulation 2 × 5 000 grün. Abzüge: P3v6-N2 (Fall a, echt, selten) und P3v6-N1 (vermuteter Wettlauf zwischen Stil-Thread und Zeigen, neu durch den Fix). |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.8 | Unverändert; weiter ohne Hiding-Modus Cloak (dokumentiert). |
| Testqualität & Abdeckung | 15 % | 8.7 | Reviewer-Tests übernommen (`tests_p3v5.rs`). Die Simulation folgt dem neuen Pfad (`sim.rs:1248-1275`) und hat jetzt Stapel-Gruppen. Lücken: Der offene Fall (a) liegt nur als Seed-Datei im Archiv; `RestoreToNormal` ist in der Simulation atomar, der Wettlauf mit dem Zeigen ist nicht modelliert (P3v6-N1); ein Policy-Test ist in Release rot (P3v6-N3); weiter kein Integrationstest des echten Executors (R3-7). |
| Performance / geringe Last | 10 % | 8.9 | `restores_maximized` ist ein `GetWindowPlacement` ohne Nachricht an das Fenster, nur beim Zeigen eines markierten, minimierten Fensters. Vernachlässigbar. |
| Codequalität | 10 % | 8.7 | `restore_to_normal` fasst die zwei Aufrufer zusammen; die Kommentare zu `unmaximize` und `unmaximize_now` erklären Rückfall und Reihenfolge genau. Abzug wie zuvor: viele Executor-Maps. `moved_elsewhere` unterscheidet nicht zwischen eigenen und fremden Bewegungen (Ursache von P3v6-N2). |
| Dokumentation | 10 % | 8.9 | CHANGELOG beschreibt das neue Verhalten („returns in its normal state when Tessera shows it or you restore it“); die Modul-Doku des Kerns nennt das sofortige Ändern der Platzierung (D-4). Dass ein Ziel nach einer Bewegung durch Win+Pfeil oder die Anwendung verfällt, steht nur im Trait (`platform.rs:150-163`), nicht in `daemon.md`. |

Rechnung: 0.35·8.7 + 0.20·8.8 + 0.15·8.7 + 0.10·8.9 + 0.10·8.7 + 0.10·8.9
= 3.045 + 1.760 + 1.305 + 0.890 + 0.870 + 0.890 = **8.76 ≈ 8.8**

## Status der Befunde aus Versuch 5
| Befund | Status | Beleg |
|---|---|---|
| **P3v5-N1** (Niedrig): minimiert verstecktes Fenster beim Zeigen kurz maximiert | **behoben** | `win/platform.rs:387-397` (`RestoreToNormal` sofort, Markierung bleibt), `:404-410`, `:414-424` (zweites `SW_SHOWNOACTIVATE` nur bei `restores_maximized`); Simulation `sim.rs:1248-1275`; `tests_p3v5::ok_minimize_hidden_maximized_window_shown_by_tessera_comes_back_normal` (Zwischenzustand nie maximiert). Nebenwirkung siehe P3v6-N1. |
| R3-4 Wettlauf Mover-Thread / neue Position | **unverändert offen** (dokumentiert) | — |
| R3-7 Kein Integrationstest des echten Executors | **offen** | — |
| Offener Fall (a) der Simulation (`README.md`) | **bestätigt**, eingestuft als P3v6-N2 | siehe unten |

## Ausgeführte Prüfungen
- **Stand:** Worktree per `git reset --hard dev` auf `28e2418`; Windows 11, `cargo +1.97.0`.
- **Diffs gelesen:** `git show 73102ad` (`win/platform.rs`, `manager/sim.rs`,
  `manager/tests_p3v5.rs`), `git show 3a6c1ce` (`sim.rs`); dazu `win/worker.rs:180-196`
  (`responsive`), `:407-426` (`restore_to_normal`), `manager.rs:1110-1126`, `win/platform.rs:851-871`.
- `cargo +1.97.0 clippy -p tessera-daemon … --all-targets --locked -- -D warnings` sauber; `cargo fmt --all -- --check` sauber.
- `cargo +1.97.0 test -p tessera-daemon` in Debug grün, in Release ein Policy-Test rot (P3v6-N3;
  Zahlen in „Testläufe“ unten).
- **Simulation:** `PROPTEST_CASES=5000 cargo test -p tessera-daemon --release --lib random_desktop_sessions`
  → beide Modi grün (203 s). Der offene Fall (a) ist dabei nicht wieder aufgetreten; er ist selten.
- **Fall (a):** Die `cc`-Zeile aus `review-tests/open-random-desktop-sessions-hide.txt` habe ich
  nur im Worktree nach `crates/daemon/proptest-regressions/manager/sim.txt` gelegt. Der Lauf ist
  sofort rot (der gespeicherte Seed erzeugt heute einen anderen Ablauf, weil die Konfiguration der
  Simulation seit `3a6c1ce` Gruppenregeln hat; Orakel „misplaced windows … Tessera last asked
  for …“). Die Datei habe ich danach gelöscht.
- **Eigene Tests:** `review-tests/phase-3-attempt-6.rs`. Für den Lauf habe ich sie als Kindmodul
  der Simulation eingebunden (`tests_review_p3v6.rs` und zwei Zeilen in `sim.rs`) und danach
  wieder entfernt.
  - `bug_open_case_of_the_hide_simulation`: der Minimalfall aus der Seed-Datei, Schritt für
    Schritt mit allen Orakeln; **rot**. Ablauf siehe P3v6-N2.
  - `bug_stale_location_change_drops_the_new_target_of_a_floating_window`: der Mechanismus ohne
    internen Fehler; **rot** (das Ziel ist nach dem veralteten `LocationChanged` `None`, der
    gemeldete Rahmen ist Tesseras eigenes vorheriges Ziel).

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel
Keine.

### Niedrig

**P3v6-N1 – `RestoreToNormal` auf dem Stil-Thread kann ein gerade gezeigtes Fenster wieder minimieren (vermutet)**
- Fundstelle: `crates/daemon/src/win/platform.rs:387-397` (neu in `73102ad`: sofortiges
  `restore_to_normal` beim Entmaximieren eines minimiert versteckten Fensters);
  `crates/daemon/src/win/worker.rs:407-426`.
- Ablauf auf dem Stil-Thread: `IsIconic` (ja) → `GetWindowPlacement` (maximiert) →
  `responsive` (`SendMessageTimeoutW(WM_NULL)`, wartet, bis der Thread des Fensters seine
  Nachrichten abholt) → `SetWindowPlacement` mit `SW_SHOWMINNOACTIVE`.
- Kommen `Effect::Unmaximize` und `Effect::Show` für dasselbe Fenster kurz nacheinander, etwa im
  selben Stapel von Effekten, dann gilt: Der UI-Thread hat das Wiederherstellen mit
  `ShowWindowAsync(SW_SHOWNOACTIVATE)` schon eingereiht. Holt der Fenster-Thread während
  `responsive` zuerst `WM_NULL` und danach das Wiederherstellen ab, setzt `SetWindowPlacement`
  danach `SW_SHOWMINNOACTIVE` auf ein Fenster, das nicht mehr minimiert ist. Das Fenster ist dann
  wieder minimiert, obwohl Tessera es gezeigt hat.
  - Ein Beispiel für einen solchen Stapel: Ein von Tessera minimiertes, maximiertes Fenster wird
    auf den sichtbaren Arbeitsbereich verschoben (`detach_for_move` → `restore_native`, dann
    `Show`).
- Vor `73102ad` gab es diesen Weg nicht: Ein zurückgestelltes Entmaximieren lief erst beim Zeigen,
  hinter dem Wiederherstellen in derselben Warteschlange.
- Die Simulation kann es nicht finden, weil `Req::RestoreToNormal` dort ein einziger Schritt ist
  (`sim.rs:1016-1021`).
- Folge, falls es eintritt: Das Fenster bleibt minimiert. Im Modus `minimize` hält der Kern das
  für ein Minimieren durch den Nutzer; das Fenster bleibt in der Taskleiste erreichbar.
- Fix:
  - `IsIconic` unmittelbar vor `SetWindowPlacement` erneut prüfen (verkleinert das Fenster für
    den Wettlauf);
  - besser: Steht für das Fenster ein `RestoreToNormal` aus, das Zeigen über den Stil-Thread
    hinter dieses legen (gleiche Warteschlange);
  - oder, wenn im selben Durchlauf ein `Show` folgt, kein `RestoreToNormal` schicken und wie vor
    `73102ad` `unmaximize_now(…, restoring = true)` beim Zeigen verwenden.

  Die Simulation sollte `RestoreToNormal` in zwei Schritte teilen (prüfen, dann setzen).

**P3v6-N2 – Ein veraltetes `LocationChanged` löscht das neue Ziel eines Fensters außerhalb der Kachelung (offener Fall a)**
- Fundstelle: `crates/daemon/src/manager.rs:1110-1114` (`moved_elsewhere` bei jedem
  `LocationChanged` eines nicht gehaltenen Fensters); `crates/daemon/src/win/platform.rs:860-871`;
  Spiegel `crates/daemon/src/manager/sim.rs:1557-1566`.
- **BESTÄTIGT:**
  - `bug_open_case_of_the_hide_simulation` (Minimalfall der Seed-Datei):
    1. Das Fenster ist maximiert und wird auf Monitor 1 verschoben (Moves von Tessera stehen aus).
    2. `alt+m`: Tessera minimiert es (Auftrag eingereiht).
    3. Nach einem simulierten internen Fehler stellt der Kern Positionen neu ein.
    4. `toggle-float` verlangt den schwebenden Rahmen (192, 104, 1536 × 832). Erst jetzt kommen
       die `LocationChanged` der *älteren* Moves von Tessera an (Rahmen 1920, 0).
       `moved_elsewhere` löscht das neue Ziel.
    5. Das Minimieren läuft vor den neuen Moves, die dadurch verfallen.
    6. Die Anwendung stellt das Fenster wieder her: `window_restored` hat kein Ziel, das Fenster
       bleibt bei (1920, 0) statt im schwebenden Rahmen.
  - `bug_stale_location_change_drops_the_new_target_of_a_floating_window`: Ein schwebendes
    Fenster wird zweimal hintereinander von Tessera bewegt (`move-to-monitor 1`,
    `send-to-monitor 0`). Das `LocationChanged` der ersten Bewegung kommt nach dem zweiten
    Auftrag an und löscht dessen Ziel. Der gemeldete Rahmen ist genau Tesseras erstes Ziel.
- Folge: Wird das Fenster minimiert, bevor die neue Bewegung läuft, kommt es beim Wiederherstellen
  am alten Ort zurück. Betroffen sind schwebende Fenster, Sticky-Fenster, das Scratchpad und
  Fenster auf Arbeitsbereichen ohne Kachelung. Selten, aber seit `c8e6f7d` vorhanden.
- **Korrekturvorschlag, der R3-1 Teilfall 5 nicht wieder öffnet:** `moved_elsewhere` soll nur
  dann ein Ziel verwerfen, wenn der gemeldete Rahmen keiner ist, den Tessera selbst kürzlich
  verlangt hat.
  - Je Fenster die zuletzt verlangten Rahmen merken: das aktuelle Ziel und die zwei bis drei
    vorigen, jeweils mit Zeitpunkt.
  - `moved_elsewhere(w)`: Ist der Rahmen gleich dem Ziel → nichts. Ist er gleich einem der
    vorigen Ziele, die jünger als etwa 1 s sind → ein eigenes, veraltetes Echo, nichts verwerfen.
    Sonst → verwerfen wie heute.
  - Die Liste leeren, sobald ein `LocationChanged` das aktuelle Ziel meldet.

  Win+Pfeil oder eine Bewegung durch die Anwendung landen auf einem Rahmen, den Tessera nicht
  verlangt hat (Einrasten an Bildschirmhälften, eigene Größe der Anwendung). Sie verwerfen das Ziel
  also weiter. Die Tests aus `c8e6f7d` und `tests_p3v4` (Arbeitsbereich ohne Kachelung) bleiben
  damit grün; zusätzlich gehört `bug_stale_location_change_…` als Regressionstest dazu.
  - Nur ein Win+Pfeil, der zufällig genau auf einem eben von Tessera verlangten Rahmen landet,
    bliebe unerkannt. Das ist vertretbar.
  - Eine reine Zeitsperre (alles innerhalb von x ms nach einer eigenen Bewegung ignorieren) ist
    schlechter: Ein schnelles Win+Pfeil direkt nach `toggle-float` ginge verloren.

**P3v6-N3 – Ein Policy-Test schlägt in Release-Builds fehl**
- Fundstelle: `crates/daemon/src/manager/policy_tests.rs:232-247` (startet sich selbst mit
  `TESSERA_MACHINE_HOME`) und `:262-266` (Zusicherung „locked right away“).
- `TESSERA_MACHINE_HOME` verlegt die Maschinendateien nur in Debug-Builds (Kommentar des Tests).
  Mit `--release` liest der innere Test deshalb die echte Maschinen-Policy statt der eben
  geschriebenen und scheitert. Gelesen wird nur, geschrieben nichts. In Debug ist der Test grün.
- Folge: `cargo test -p tessera-daemon --release`, das die Reviewer für die Simulation nutzen,
  ist rot, und cargo bricht vor den Integrationstests ab.
- Fix: den Test mit `#[cfg(debug_assertions)]` versehen oder in Release mit Begründung
  `#[ignore]`n.

## Testläufe
- `cargo +1.97.0 test -p tessera-daemon` (Debug): Bibliothek 224 bestanden, 2 ignoriert (mit
  Simulation in der Standardgröße, allen `tests_p3v*`, `tests_rv3_*`, `tests_p10a*`); die
  Integrationstests `review_p8a1` bis `review_p8a6` grün.
- `cargo +1.97.0 test -p tessera-daemon --release`: Bibliothek 223 bestanden, **1 fehlgeschlagen**
  (`policy_tests::a_broken_policy_deployed_at_runtime_is_enforced_by_the_hot_reload`), 2
  ignoriert. Siehe P3v6-N3.

## Nur unter echtem Windows prüfbar
- P3v6-N1: ob und wie oft der Stil-Thread `SetWindowPlacement` nach dem Wiederherstellen ausführt,
  wenn `Unmaximize` und `Show` im selben Durchlauf kommen. Das ist mit einem echten, langsam
  antwortenden Fenster zu prüfen (etwa einer Anwendung, die `WM_NULL` verzögert).
- P3v6-N2: wie oft veraltete `LocationChanged` bei echten Anwendungen auftreten (Animationen,
  mehrere Korrekturzüge des Movers).
- Unverändert: R3-7.

## Begründung der Note
Der Fix für P3v5-N1 ist sauber gebaut: Die Platzierung ändert sich sofort, und ein Rückfall für
nicht antwortende Anwendungen bleibt. Simulation und Tests sind grün. Er öffnet aber einen
vermuteten Wettlauf zwischen Stil-Thread und Zeigen, den die Simulation nicht abbildet. Der offene
Fall (a) ist ein echter, seltener Fehler von `moved_elsewhere`; eine Korrektur, die Win+Pfeil
weiter erkennt, ist skizziert.

Rechnerisch **8.76 ≈ 8.8**. **BESTANDEN.**

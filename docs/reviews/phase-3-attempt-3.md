# Review Phase 3 – Windows-Daemon (Versuch 3)
**Note: 8.6 / 10** — BESTANDEN (Schwelle 8.5)

## Zusammenfassung
Alle Befunde aus Versuch 2 sind behoben, die vier mittleren (M1–M4) ebenso wie die sieben niedrigen (N1–N7). Jeder Fix ist durch Tests belegt. Die 14 Tests des Reviewers liegen als `crates/daemon/src/manager/tests_rv3_2.rs` in der Crate und sind grün. Die Assertions sind unverändert, bis auf zwei begründete Anpassungen an das korrigierte Verhalten.

Die wichtigsten Änderungen:
- **Mover:** Jede Positionsanforderung ersetzt, was der Mover für das Fenster noch geplant hat (`motion.rs`).
- **Executor:** Er vergisst freigegebene und zerstörte Fenster.
- **Style-Worker:** Er prüft vor jeder Änderung, ob das Fenster antwortet. Befehle für hängende Fenster warten, die übrigen laufen weiter (`style_queue.rs`).
- **Stopp:** Er wartet bis zu 2 s auf den Worker. Was offen bleibt, steht weiter in der Recovery-Liste.
- **Uncloak:** Ein Uncloak eines unsichtbaren Fensters gilt als Hide.

Die Simulation führt jetzt den echten Mover- und Style-Queue-Code aus. Neu modelliert sind hängende Anwendungen, Titelleisten und `SW_SHOW` ohne Restore. Dazu kommt ein Geometrie-Orakel. Fehlschläge werden in `proptest-regressions/` abgelegt; das funktioniert, wie meine Läufe zeigen. Clippy ist sauber, für Linux und für das Windows-Target. `cargo test -p tessera-daemon -p tessera-core` ist grün.

Neu gefunden habe ich **0 hohe, 2 mittlere und 5 niedrige Befunde**:
- **R3-1:** Ein Fix aus diesem Versuch hat eine Regression eingeführt. `window_restored` verschiebt beim Wiederherstellen auch Fenster, die Tessera **nicht mehr verwaltet**, auf ihre alte Kachel. Beispiel: `unmanage`, Fenster wegziehen, minimieren, wiederherstellen. Das Fenster springt zurück.
- **R3-2:** Der eigene Property-Test ist im **Standardmodus (Hide)** bei 10 000 Fällen nicht grün. Zwei Läufe, zwei verschiedene Fehlschläge:
  - ein Fremdfenster wird angezeigt;
  - ein Fenster bleibt nach einem sauberen Stopp versteckt und fehlt in der Recovery-Liste.

  Beide Fälle sind seltene Wettläufe, aber nach den eigenen Orakeln echte Fehler.

Die gewichtete Rechnung ergibt **8.6**. Die Phase ist bestanden; R3-1 und R3-2 sollten trotzdem zeitnah behoben werden.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.4 | M1–M4 und N1–N7 sind behoben und durch Tests belegt; die Fixes sind sauber eingegrenzt (Mover, Freigabe im Executor, hängende Fenster, Uncloak). Dagegen stehen zwei neue mittlere Fehler. R3-1 ist eine Regression aus 3797029 und tritt in einem normalen Bedienablauf auf. R3-2 sind seltene Wettläufe; einer davon lässt ein Fenster nach einem Stopp dauerhaft versteckt. Dazu kommen niedrige Reste (R3-4, R3-5). |
| Feature-Vollständigkeit vs. komorebi | 20 % | 8.7 | Pass-through funktioniert jetzt auch in Oneshot-Modi und mit losgelassenen Modifiern. App-Namen (Dateibeschreibungen) werden im Hintergrund gelesen. Titelleisten sind hängesicher. Weiterhin fehlt der Hiding-Modus **Cloak** (komorebi-Default); die Begründung ist dokumentiert (`daemon.md:82-83`). |
| Testqualität & Abdeckung | 15 % | 8.5 | Deutlich besser: Die Simulation nutzt `motion.rs` und `style_queue.rs` direkt. Neu sind das Geometrie-Orakel, hängende Anwendungen samt Prozessende, Titelleisten, `SW_SHOW`, gespeicherte Fehlschläge und erweiterte Regressionstabellen. 103 Daemon-Tests, die Reviewer-Tests sind übernommen. Abzüge: Der Property-Test ist bei 10 000 Fällen im Standardmodus zweimal rot (R3-2). Der Executor-Spiegel ist weiterhin von Hand geschrieben, und es gibt kein Orakel „Tessera bewegt keine nicht verwalteten Fenster“ (R3-1 bleibt unentdeckt). Ein Integrationstest des echten Executors auf Windows fehlt (eingeräumt). |
| Performance / geringe Last | 10 % | 8.9 | Dateibeschreibungen werden auf einem eigenen Thread gelesen; ein Hotkey wartet höchstens 100 ms (`win/platform.rs:45-47`). Hängende Fenster blockieren weder den Manager noch andere Fenster. Rest: Die Erreichbarkeitsprüfung kostet den Worker bis zu 200 ms pro Änderung an einem träge antwortenden Fenster (`worker.rs:32`, `:142-158`). Das ist unkritisch. |
| Codequalität | 10 % | 8.6 | Gut: Die Mover-Entscheidung und die Queue-Politik sind portabel und werden von Produktion und Simulation gemeinsam genutzt. Die Kommentare sind klar, die Lints strikt. Abzüge: Der Executor hält seinen Zustand jetzt in zehn Maps und Sets, die ad hoc bereinigt werden. R3-1 ist wieder ein vergessener Eintrag, wie M2. Die Freigabelogik in `Manager::flush` (`manager.rs:814-847`) ist mit `parked_hidden` und `released_minimized` schwer zu überblicken, und genau dort liegt R3-2b. |
| Dokumentation | 10 % | 8.7 | Die falschen Aussagen aus Versuch 2 sind korrigiert (M2, M3, N3, N7). Neu sind Abschnitte zu Moving Windows, Retry und Pass-through. Reste: Einige Aussagen sind zu stark: `daemon.md:64-66` („never jumps back“), `:215-217` und die Begründung zweier akzeptierter Wettläufe in `sim.rs` (R3-3, R3-6). |

Rechnung: 0.35·8.4 + 0.20·8.7 + 0.15·8.5 + 0.10·8.9 + 0.10·8.6 + 0.10·8.7
= 2.940 + 1.740 + 1.275 + 0.890 + 0.860 + 0.870 = **8.575 ≈ 8.6**

## Ausgeführte Prüfungen
- **Arbeitskopie:**
  - Worktree `agent-a397cc90246ebe704`, auf **HEAD 3df2b8b** (Fast-Forward war nicht nötig).
  - Geprüft wurde der Diff seit dem Stand von Versuch 2 (b7720c3) in `crates/daemon`, `crates/core` und `docs/daemon.md`, mit den Commits c6fe65a, 3797029, fe7bff1 und 95fdadc.
- **Clippy:**
  - `cargo clippy --workspace --all-targets -- -D warnings` → sauber.
  - `cargo clippy -p tessera-daemon --target x86_64-pc-windows-gnu --all-targets -- -D warnings` → sauber.
- **Tests:** `cargo test -p tessera-daemon -p tessera-core` →
  - Kern: **241 passed, 3 ignored**.
  - Daemon: **103 passed, 2 ignored**, darunter alle 14 Tests in `tests_rv3_2.rs`.
- **Property-Tests:** `random_desktop_sessions_{hide,minimize}`, Release, `PROPTEST_CASES=10000`, zwei Läufe mit zufälligem Seed:
  - Lauf 1: Minimize grün. Hide **rot nach 8 916 erfolgreichen Fällen**, „foreign window shown“ (R3-2a).
  - Lauf 2: Minimize grün. Hide **rot nach 7 488 erfolgreichen Fällen**, „after a stop: … still hidden“ (R3-2b).
  - Insgesamt: 2 Fehlschläge in 40 000 Fällen, beide im Standardmodus.
  - Die Fehlschläge wurden nach `crates/daemon/proptest-regressions/manager/sim.txt` geschrieben; der Mechanismus funktioniert. Ich habe die Datei danach wieder entfernt. Die minimalen Eingaben stehen in den Tests unten.
- **Eigene Tests:** 5 Stück in `review-tests/phase-3-attempt-3.rs`.
  - Sie werden vorübergehend per `#[path]` als Untermodul von `manager/sim.rs` eingebunden. So nutzen sie den Executor-Spiegel, den echten Mover-Code und alle Orakel der Simulation.
  - Clippy mit eingebundenen Tests ist sauber. `sim.rs` wurde danach wiederhergestellt; `git status` zeigt nur die neue Testdatei.
  - **rot (Fehler):**
    - `review_p3v3_restored_unmanaged_window_jumps_back_to_its_old_tile_bug` (R3-1): Das Fenster liegt nach dem Ziehen bei (1260,120), nach Minimieren und Wiederherstellen wieder bei (960,0).
    - `review_p3v3_window_hidden_by_its_application_after_a_user_minimize_is_shown_bug` (R3-2a)
    - `review_p3v3_cloaked_window_hidden_again_stays_hidden_after_a_stop_bug` (R3-2b)
  - **grün (Belege):**
    - `review_p3v3_unmanaged_window_stays_where_the_user_put_it`: Ohne Minimieren bleibt das Fenster liegen, die Bewegung kommt also aus `window_restored`.
    - `review_p3v3_cloaked_window_hidden_again_is_not_in_the_recovery_list`: Nach R3-2b kennen weder Kern noch Recovery-Datei das versteckte Fenster.
- **Manuelle Prüfung:**
  - `motion.rs`, `style_queue.rs`, `descriptions.rs`, `win/mover.rs`, `win/worker.rs`, `win/platform.rs` und `win/ui.rs` (Pass-through).
  - `manager.rs`: Start-Recovery, `flush`, `on_raw`, `shutdown`, `restore_desktop`, `emergency_restore`.
  - `store.rs` (Retry), die Kernänderungen (`events.rs`, `wm/mod.rs`), `sim.rs` (Modell, Orakel, akzeptierte Grenzen, Regressionstabellen), `nightly.yml`.

## Status der Befunde aus Versuch 2
| Befund | Status | Beleg |
|---|---|---|
| M1 Fix-up setzt spätere Position zurück | **behoben** (Rest: R3-4) | `motion.rs:77-104` (jede Anforderung erzeugt `Cancel`, `Fixup` oder `Animate`), `:166-186` (ersetzt den anstehenden Fix-up); `win/platform.rs:274-281`, `:355` (Hide), `:756`. Unit-Tests `motion.rs:266-287` und beide M1-Tests in `tests_rv3_2.rs` grün; Geometrie-Orakel der Simulation (`sim.rs:1944-1975`). |
| M2 Executor vergisst freigegebene Fenster nicht | **behoben** | `manager.rs:816-845` (`release_window` bei Freigabe ohne Show), `:893-904` (`forget_window` bei jedem Destroy); `win/platform.rs:747-758`; Kern `events.rs:157-172` (Restore auch nach `SW_SHOW`). Alle drei M2-Tests grün, `SW_SHOW` in der Simulation modelliert (`AppReveal`). Rest: Für *sichtbare* Fenster, die der Kern freigibt, bleibt `targets` stehen (R3-1). |
| M3 Stopp wartet nicht auf den Style-Worker | **behoben** | `style_queue.rs:26-57` (Warten pro Fenster, die anderen laufen weiter), `win/worker.rs:140-158` (`SendMessageTimeoutW(WM_NULL, SMTO_ABORTIFHUNG, 200 ms)`), `:124-133` (`flush`); `manager.rs:512-534` (bis zu 2 s, ausstehende Fenster bleiben gelistet), `:1374-1395` (Notfallpfad), `:1408-1420` (Titelleiste erst nach Bestätigung aus der Liste). In der Simulation mit hängenden Anwendungen und Prozessende geprüft; auf Windows nicht integrativ getestet. |
| M4 Uncloak eines von der Anwendung versteckten Fensters | **behoben** | `manager.rs:874-880` (unsichtbar beim Uncloak → `WindowHidden`). Der minimale Fall steht in der Regressionstabelle. Minimize-Modus grün in 2 × 10 000 Fällen. |
| N1 `manage` mit veralteter Vordergrund-Info | **behoben** | `manager.rs:871`, `:889`, `:906` (Hide/Minimize des Vordergrundfensters gehen an den Kern); Kern `wm/mod.rs:446-451`. Die drei N1-Tests sind grün. |
| N2 Recovery-Schreibfehler ohne Wiederholung | **behoben** | `store.rs:149-200` (Retry jede Sekunde, `flush` wiederholt alles). Test grün. |
| N3 MFF auf alten Rahmen | **behoben** (für verwaltete Fenster) | `win/platform.rs:781-785`, `manager.rs:919-930`. Test grün. Nicht verwaltete Fenster: siehe R3-1. |
| N4 Pass-through in Oneshot-Modi | **behoben** (Rest: R3-5) | `manager.rs:977-985` (erst durchreichen, dann neu registrieren). Test grün. |
| N5 Modifier beim Pass-through | **behoben** | `win/ui.rs:470-494` (fehlende Modifier werden um die Taste herum injiziert). |
| N6 Plattenzugriff auf dem Manager-Thread | **behoben** | `descriptions.rs` (eigener Thread, Vorabruf beim Fokus `manager.rs:909-916`, Wartezeit ≤ 100 ms). Rest: Wird die Beschreibung nicht rechtzeitig gelesen, greift die App-Bindung beim ersten Hotkey nicht (nur Debug-Log). Vertretbar. |
| N7 Doku zur Last | **behoben** | `docs/daemon.md:210-224`. Kleiner Rest siehe R3-6. |

## Stärken
- **Gemeinsamer Code für Produktion und Simulation:** `motion.rs` und `style_queue.rs` sind portabel. Die Simulation prüft also die tatsächliche Entscheidungslogik von Mover und Worker, keine Kopie davon. Das beantwortet die Hauptkritik aus Versuch 2.
- **Hängesicherheit zu Ende gedacht:** Die Erreichbarkeitsprüfung pro Fenster sorgt dafür, dass ein hängendes Programm weder die Fensterverwaltung noch die Änderungen anderer Fenster aufhält. Der Stopp wartet begrenzt. Ausstehende Titelleisten und Transparenzen bleiben in der Recovery-Liste, Titelleisten bis zur Bestätigung. Der Notfallpfad nach einer Panic im Stopp arbeitet nur mit der Recovery-Liste.
- **Minimize-Modus konsistent:** Für Fenster, die Tessera minimiert und die Anwendung zusätzlich versteckt hat, gilt jetzt eine einheitliche Regel: freigeben, gelistet lassen und beim nächsten Show wiederherstellen. Sie gilt auch über Stopp und Neustart (`released_minimized`, `adopt_released_minimized`).
- **Simulation:** Neu sind das Geometrie-Orakel, hängende Anwendungen, Titelleisten, `SW_SHOW` und der TTL-Bezug ab dem Absenden einer Anforderung. Fehlschläge werden reproduzierbar abgelegt, der nächtliche Lauf lädt sie hoch. Die Simulation findet weiterhin echte Fehler (R3-2), ist also ein wirksames Werkzeug.
- **Doku:** `daemon.md` beschreibt das geänderte Verhalten (Stopp, Moving Windows, Pass-through, Retry, Last) jetzt ehrlich und genau.

## Bewertung der akzeptierten Wettläufe
Der Versuch nimmt vier neue Fälle als „nicht unterscheidbar“ in die akzeptierten Grenzen auf (`sim.rs:62-118`):
1. **Der Nutzer minimiert kurz vor Tessera ein Fenster per `minimize`-Befehl.** Gerechtfertigt: Beide Minimierungen sehen gleich aus und haben dieselbe Absicht.
2. **Titelleisten bei verlorenen Schreibvorgängen** (`caption_waived`, Grenze 7). Gerechtfertigt, analog zur Transparenz.
3. **Hide-Modus: Der Nutzer minimiert kurz vor Tessera, danach Wechsel auf Minimize-Hiding.** Vereinfachend, nicht unterscheidbar ist das nicht. Der Kern weiß über `self_hidden == Hide`, dass er das Fenster mit `SW_HIDE` versteckt und nie minimiert hat. `on_minimized` (`events.rs:365-367`) prüft aber zuerst den aktuellen Modus. **VERMUTET** nach Codeanalyse; `self_hidden` wird beim Moduswechsel nicht umgeschrieben (`wm/mod.rs:1462`).
4. **Minimize-Modus: Der Nutzer minimiert, nachdem der Executor ein Minimieren übersprungen hat.** Vereinfachend: Der Executor weiß, dass er nichts gesendet hat (`win/platform.rs:364`), und könnte die Erwartung des Kerns zurücknehmen.

Fazit: Alle vier Fälle sind extrem selten (Moduswechsel zur Laufzeit bzw. Hide durch die Anwendung, Show und Minimize innerhalb weniger Millisekunden). Sie zu akzeptieren ist vertretbar. Die Begründung „nicht unterscheidbar“ stimmt aber für 3 und 4 nicht; ehrlicher wäre „bewusst vereinfacht“ (R3-3).

## Gefundene Probleme

### Kritisch
Keine.

### Hoch
Keine.

### Mittel

**R3-1 – Wiederherstellen verschiebt Fenster, die Tessera nicht (mehr) verwaltet, auf ihre alte Kachel**
- **Fundstellen:**
  - `crates/daemon/src/win/platform.rs:760-779`: `window_restored` bewegt das Fenster auf `targets`, falls keine aufgeschobene Position vorliegt.
  - `manager.rs:881-884`: Die Methode wird bei `MinimizeEnd` **jedes** Fensters aufgerufen.
  - `targets` wird nur durch `release_window` (`platform.rs:747-758`, aufgerufen nur für Fenster, die aus der Hidden-Liste fallen: `manager.rs:837`, `:471`), `forget_window` (Destroy) und `moved_by_user` gelöscht.
  - `moved_by_user` gilt nur für verwaltete Fenster (`manager.rs:919-930`).
  - `unmanage` gibt das Fenster im Kern ohne Effekt frei (`core/src/wm/commands.rs:274-281`).
  - Eingeführt mit 3797029 („A restored window is moved to the frame Tessera last asked for“). Die Trait-Doku `platform.rs:136-139` schränkt das nicht auf verwaltete Fenster ein.
- **BESTÄTIGT** im Executor-Spiegel der Simulation (`sim.rs:1490-1508`, entspricht dem Windows-Code Zeile für Zeile): `review_p3v3_restored_unmanaged_window_jumps_back_to_its_old_tile_bug`. Kachel (960,0), vom Nutzer nach (1260,120) gezogen, nach Minimieren und Wiederherstellen wieder (960,0). Ohne Minimieren bleibt es liegen (Beleg-Test grün).
- **Szenario:**
  1. Der Nutzer nimmt ein Fenster mit `unmanage` aus der Kachelung, um es frei zu platzieren, und zieht es an eine andere Stelle.
  2. Später minimiert er es und holt es aus der Taskleiste zurück.
  3. Tessera schiebt das nicht verwaltete Fenster auf seine frühere Kachel, also über das Nachbarfenster.
  4. Dasselbe gilt für Fenster, die der Kern aus anderen Gründen freigibt (z. B. eine Titelregel greift nach einer Titeländerung).
  5. Ebenso für **verwaltete** Floating-Fenster, die ohne MoveSize-Ereignis bewegt wurden (Win+Pfeil, Win+Shift+Pfeil, die Anwendung selbst). **VERMUTET.**
- **Warum die Simulation es nicht findet:** Das Geometrie-Orakel prüft nur Fenster, die der Kern anordnet (`sim.rs:1953-1966`).
- **Fix:**
  - `targets` (und den Mover-Eintrag) verwerfen, sobald der Kern ein Fenster nicht mehr verwaltet, z. B. durch einen Abgleich der verwalteten Menge in `flush` oder `release_window` für jede Freigabe.
  - MoveSizeStart/End auch nicht verwalteter Fenster an `moved_by_user` geben.
  - Für Floating-Fenster `targets` bei `LocationChanged` verwerfen, wenn kein Move von Tessera unterwegs ist.
  - Orakel ergänzen: „Tessera bewegt keine Fenster, die es nicht anordnet“.

**R3-2 – Property-Test im Standardmodus (Hide) bei 10 000 Fällen nicht grün**
- Zwei Läufe mit `PROPTEST_CASES=10000`, zwei unterschiedliche Fehlschläge. Beide sind nach den eigenen Orakeln **nicht** akzeptierte Fälle.
- **R3-2a – Ein Fenster, das seine Anwendung versteckt hat, wird angezeigt**
  - Minimale Eingabe: `Spawn{slot 7, Player, variant 1, share 1}, Command(26) (send-to-scratchpad), Settle, AppShow(7), Minimize(7), Deliver(1), AppHide(7), Run(0)`.
  - Ablauf:
    1. Das Fenster liegt im Scratchpad (von Tessera mit `SW_HIDE` versteckt).
    2. Die Anwendung zeigt es, der Nutzer minimiert es sofort. Tessera verarbeitet das `Shown` erst jetzt, also sichtbar und minimiert.
    3. Die Anwendung versteckt es wieder (Tray).
    4. Beim verspäteten `MinimizeStart` (Info: unsichtbar) hält der Kern das Minimieren für das eines von ihm mit `SW_HIDE` versteckten Fensters und zeigt es (`ShowNa`).
  - Fundstellen:
    - Kern `events.rs:179-185`: Das „im minimierten Zustand gezeigte“ Fenster behält `self_hidden`, obwohl es sichtbar war.
    - `events.rs:396-401`: `record_user_minimize` zeigt allein wegen `self_hidden == Hide`.
  - Folge: Ein Tray-Programm erscheint als Taskleisten-Schaltfläche.
  - **BESTÄTIGT** (`review_p3v3_window_hidden_by_its_application_after_a_user_minimize_is_shown_bug`).
- **R3-2b – Ein Fenster bleibt nach einem sauberen Stopp versteckt und steht nicht in der Recovery-Liste**
  - Minimale Eingabe: `[(3, Player)]; Spawn{slot 4, Follow, variant 3}, Deliver(1), Cloak(3), Run(242), Deliver(3), Command(0), Hotkey(61), Deliver(1), RunAll, Run(0)`.
  - Ablauf:
    1. Ein verwaltetes Fenster liegt auf einem anderen virtuellen Desktop (gecloakt).
    2. Zwei schnelle Workspace-Wechsel zeigen es (`ShowNa`) und verstecken es wieder (`SW_HIDE` noch in der Queue).
    3. Das `Shown` des ersten Wechsels wird verarbeitet, solange das Fenster noch sichtbar und gecloakt ist. Der Kern parkt es und streicht `self_hidden` (`events.rs:146-154`). Die Prüfung auf einen ausstehenden Hide kommt erst danach (`:187`).
    4. Der Manager stuft es nach der *aktuellen* Sichtbarkeit nicht als „geparkt und versteckt“ ein (`manager.rs:821-833`). Er gibt es frei und streicht es aus der Recovery-Liste (`:837`, `:844`).
    5. Dann läuft das `SW_HIDE`.
  - Folge:
    - Weder der Stopp noch der nächste Start zeigen das Fenster. Es bleibt unsichtbar, bis die Anwendung es selbst zeigt; das ist die Fehlerklasse „Fenster dauerhaft verloren“.
    - Auslöser sind virtuelle Desktops zusammen mit zwei Workspace-Wechseln innerhalb weniger Millisekunden, z. B. bei schnellem Tippen oder einer gehaltenen `cycle-workspace`-Taste.
  - **BESTÄTIGT** (`review_p3v3_cloaked_window_hidden_again_stays_hidden_after_a_stop_bug`, Beleg `…_is_not_in_the_recovery_list`).
- **Bewertung:**
  - Beide Auslöser sind selten; deshalb nur „Mittel“.
  - Der nächtliche Lauf mit 25 000 Fällen je Modus dürfte damit regelmäßig rot sein: 2 Fehlschläge in 20 000 Hide-Fällen. **VERMUTET.**
  - Die Aussage, die Simulation sei grün, trifft auf HEAD nicht zu.
- **Fix:**
  - R3-2a: Ein `Shown` mit `visible` (auch minimiert) bei bereits verbrauchtem Hide-Echo beendet `self_hidden`. Alternativ zeigt `record_user_minimize` nur, wenn kein `Shown` seit Tessera's Hide gesehen wurde.
  - R3-2b: Im Cloak-Zweig von `on_shown` zuerst `hide_outstanding` prüfen. Im Manager ein Fenster mit noch ausstehendem eigenem Hide nicht freigeben.
  - Beide minimalen Sitzungen in die Regressionstabelle `regressions_hide` aufnehmen.

### Niedrig
- **R3-3 – Zwei der neu akzeptierten Wettläufe sind unterscheidbar**
  - Siehe „Bewertung der akzeptierten Wettläufe“, Fälle 3 und 4.
  - Fundstellen: `sim.rs:80-90`, `events.rs:365-367`, `win/platform.rs:364`.
  - Die Fälle sind extrem selten, die Akzeptanz ist vertretbar. Die Begründung „cannot be told apart“ ist aber zu stark und verdeckt zwei mögliche Korrekturen.
  - Fix: Im Kern `self_hidden` vor dem aktuellen Modus prüfen; übersprungene Minimierungen dem Kern melden; oder die Doku auf „vereinfacht“ ändern.
- **R3-4 – Rest von M1: Wettlauf zwischen Mover-Thread und neuer Position**
  - Fundstellen: `win/mover.rs:61-69`, `win/platform.rs:274-281`.
  - Der Mover nimmt einen fälligen Fix-up aus dem Zustand (`due`), bevor er ihn ausführt. Sendet der Manager genau dann eine neue Position, kommt das `Cancel` zu spät. Die beiden asynchronen `SetWindowPos` können in beliebiger Reihenfolge beim Zielthread ankommen.
  - Das Zeitfenster sind Mikrosekunden pro Monitorwechsel. **VERMUTET**, nicht testbar ohne Windows.
  - `docs/daemon.md:64-66` („never jumps back“) ist deshalb etwas zu stark.
  - Fix: Generationszähler pro Fenster, den der Mover vor dem `SetWindowPos` prüft (unter einem gemeinsamen Lock), oder Fix-ups über den Manager-Thread ausführen.
- **R3-5 – Rest von N4: Oneshot-Ende registriert den Basissatz sofort nach der Injektion**
  - Fundstellen: `win/ui.rs:421-447` (`set_hotkeys` leert `PASSING` und registriert sofort), `:498-523` (der Pass-through verzögert die Neuregistrierung sonst um `PASS_THROUGH_MS = 60`).
  - Enthält der Basissatz dieselbe Kombination wie die durchgereichte Taste des Oneshot-Modus, kann die injizierte Taste den neu registrierten Hotkey auslösen, statt die Anwendung zu erreichen. **VERMUTET**; setzt eine doppelt belegte Kombination voraus.
  - Fix: Basissatz-Kombinationen, die gerade durchgereicht werden, erst nach `PASS_THROUGH_MS` registrieren.
- **R3-6 – Doku-Reste**
  - `docs/daemon.md:215-217`: „Hide, minimize and move notifications of windows Tessera does not manage … are dropped without asking Windows anything“. `MinimizeEnd` nicht verwalteter Fenster ruft aber `window_restored` (IsIconic, IsZoomed) und `window_info` auf (`manager.rs:881-884`).
  - `platform.rs:136-139` und `daemon.md:66-67` beschreiben das Verschieben beim Wiederherstellen ohne Einschränkung auf verwaltete Fenster (R3-1).
  - `daemon.md:64-66` siehe R3-4; `sim.rs:80-90` siehe R3-3.
- **R3-7 – Testlücken**
  - Kein Integrationstest des echten Executors auf dem Windows-Runner. Das war Punkt 5 aus Versuch 2 und ist eingeräumt.
  - Der Executor-Spiegel (`sim.rs`, `Executor`, „keep the two in sync“) ist weiter Handarbeit. R3-1 liegt genau in einem gespiegelten Teil, den kein Orakel prüft.
  - Animationen werden nicht modelliert (eingeräumt; Standard ist aus).
  - Die Nebenläufigkeit zwischen Mover-Thread und Manager wird nicht modelliert (R3-4).

Hinweis: Keiner der Befunde betrifft die komorebi-Migration, Nanoleaf, Govee oder Razer.

## Was für eine höhere Note nötig wäre
1. **R3-1 beheben:** `targets` bei jeder Freigabe durch den Kern verwerfen und MoveSize nicht verwalteter Fenster beachten. Dazu ein Orakel „keine Bewegung nicht angeordneter Fenster“.
2. **R3-2 beheben** und beide Sitzungen in `regressions_hide` aufnehmen. Danach mindestens 2 × 25 000 Fälle je Modus grün, so wie es der nächtliche Lauf verlangt.
3. **Integrationstest des echten Executors** auf dem Windows-Runner: Testfenster im eigenen Prozess, eines davon hängend. Prüfen: Hide/Show in beiden Modi, Restore nach Minimieren, Transparenz, Titelleiste, Stopp mit hängendem Fenster.
4. R3-3 bis R3-6 korrigieren bzw. die Doku präzisieren.
5. Mittelfristig den Executor-Zustand bündeln: ein Zustandsobjekt pro Fenster statt zehn Maps. Dann kann ein „vergessener Eintrag“ (M2, R3-1) strukturell nicht mehr entstehen.

## Begründung der Note
**Was für die Note spricht:**
- Alle elf Befunde aus Versuch 2 sind behoben, mit Tests. Die Reviewer-Tests sind Teil der Crate.
- Die Fixes sind sauber und gehen über das Verlangte hinaus: portable Mover- und Queue-Logik, hängesicherer Worker, begrenzter Stopp mit Recovery-Rest, konsistente Minimize-Regeln über Neustarts.
- Die Simulation ist jetzt deutlich näher am echten Executor. Sie findet weiterhin echte Fehler, und Fehlschläge sind reproduzierbar.
- Clippy (Linux und Windows) und die Testsuite sind grün. Die Doku ist überwiegend korrekt und ehrlich.

**Was dagegen spricht:**
- R3-1 ist eine Regression aus diesem Versuch und tritt in einem normalen Bedienablauf auf.
- Der eigene Property-Test ist im Standardmodus bei moderater Größe nicht grün. Einer der beiden Fälle verliert ein Fenster, wenn auch nur bei einem seltenen Wettlauf.
- Der echte Executor ist weiterhin nur über einen handgeschriebenen Spiegel getestet.

Die gewichtete Rechnung ergibt **8.6** und liegt damit über der Schwelle von 8.5. Die Phase ist bestanden. R3-1 und R3-2 sollten trotzdem vor einem breiteren Einsatz behoben werden; der nächtliche Lauf wird sonst regelmäßig rot sein.

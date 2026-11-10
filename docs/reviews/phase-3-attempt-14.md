# Review Phase 3 – Windows-Daemon (Versuch 14, Nachprüfung: P3v13-N1 bis N6)
**Note: 9.0 / 10** — BESTANDEN (Schwelle 8.5)

Kurze Nachprüfung der zwei lokalen Commits auf `dev` (`19114dd..68de459`): `daafafd` (Befunde
von Versuch 13 im Daemon: `make_opaque`, `set_host_alpha`, Simulation, Kommentar im Stopp-Pfad,
Doku) und `68de459` (nebula: kleinere Bahnen bei großen Wolken, erweiterter WARP-Test). Kriterien
und Gewichte wie in Versuch 13. Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-3-attempt-14.rs` (zwei Makro-Gruppen). Zum Ausführen habe ich sie temporär
per `include!` an `win/worker.rs` und `manager/sim.rs` angehängt. Danach habe ich beide Dateien
aus Sicherungskopien zurückgesetzt, ebenso eine Mutation (siehe unten); `git diff` ist leer.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.9 | N1 ist an der Wurzel behoben: Ein Fenster, das nicht antwortet, bleibt durchscheinend und damit für den nächsten Start erkennbar. Absturz, Stopp, Neustart und doppelter Stopp stimmen; die Simulation spiegelt das. N6 ist sicher. Abzug: Ein beschäftigtes Fenster mit Fokus bleibt bis zu etwa 1.2 s durchscheinend (P3v14-N1). Ein sehr enges Zeitfenster kann den alten Zustand noch erzeugen (P3v14-N2). |
| Feature-Vollständigkeit | 20 % | 9.0 | Alle sechs Befunde sind behandelt, N5 als Punkt in der Checkliste. Offen bleiben wie bisher Klick, Ziehen und Umbenennen auf dem erhöhten Desktop. |
| Testqualität & Abdeckung | 15 % | 9.1 | Die Reviewer-Tests sind sinnvoll übernommen. Der rote N1-Test wurde durch einen besseren ersetzt: ein echtes Fenster, dessen Thread nicht mehr antwortet. Die Mutation (alte Reihenfolge in `make_opaque` und in der Simulation) lassen 5 Tests scheitern. Abzug: Die Grenze des Helligkeitstests ist weit lockerer als der zugesicherte Wert (P3v14-N3). |
| Performance / geringe Last | 10 % | 8.7 | Für hängende Fenster etwas billiger als vorher, weil der Ping jetzt zuerst kommt. Die Kosten eines Fokuswechsels (N5) sind unverändert und nur dokumentiert. Der Shader rechnet eine Multiplikation mehr. |
| Codequalität | 10 % | 9.1 | Klein und gut kommentiert, mit vollständigen `SAFETY`-Kommentaren. Die Testhilfen (`builtin`, `with_shader`, `Case`) sind ordentlich. |
| Dokumentation | 10 % | 9.0 | N2, N3 und N4 sind sprachlich korrekt gefasst. `daemon.md` nennt den Kompromiss („stays translucent until it does, also over a restart“). Die CHANGELOG-Angabe deckt sich mit den Messwerten. |

Rechnung: 0.35·8.9 + 0.20·9.0 + 0.15·9.1 + 0.10·8.7 + 0.10·9.1 + 0.10·9.0
= 3.115 + 1.800 + 1.365 + 0.870 + 0.910 + 0.900 = **8.96 ≈ 9.0**

## Status früherer Befunde
| Befund | Status |
|---|---|
| P3v13-N1 (Mittel) | **Behoben.** `make_opaque` pingt zuerst (`worker.rs:352`). Antwortet das Fenster nicht, bleibt es unverändert durchscheinend und gelistet. Beim nächsten Start erkennt `reset_alpha` es an Alpha < 255, übernimmt es und entschichtet es, sobald es antwortet. Die Simulation setzt Alpha erst nach der Antwort auf 255 (`sim.rs:1432-1438`, `:1447-1452`). Der Kompromiss ist vertretbar, siehe P3v14-N1. |
| P3v13-N2 (Niedrig) | Behoben (Kommentar auf „speed 1 und Vielfache von 0.25“ eingeschränkt, `shader.hlsl:67-68`). |
| P3v13-N3 (Niedrig) | **Behoben.** Neu: `r = 0.25·min(scale, 1.5)/1.5` (`shader.hlsl:71`). Gemessen (WARP): scale 0.5 → 1.22 / 4.2 % (vorher 1.86 / 10.5 %), 1.0 → 1.31 / 5.5 % (vorher 1.47), 1.5 → 1.29 / 5.0 %, 2.5 → 1.14, 8 → 1.06, speed 5 → 1.20, speed 0.25 → 1.19, spät im Zyklus → 1.31. Die Bewegung bleibt deutlich (mindestens 1.37 Stufen/s). |
| P3v13-N4 (Niedrig) | Behoben (`manager.rs:674-677`). |
| P3v13-N5 (Niedrig) | Dokumentiert: Punkt in der Checkliste von `HANDOFF.md`. Die Kosten bleiben; die Prüfung am Rechner steht aus. |
| P3v13-N6 (Niedrig) | **Behoben, sicher.** `set_host_alpha` schreibt nur, wenn der Alpha-Wert abweicht. Bei Look 255 schreibt es also nur, wenn der Host unter 255 steht. Das ist dieselbe Regel, die `restore_icon_host` bei Start und Stopp schon anwendet; neu ist nur, dass sie auch im Betrieb greift. Die Shell selbst setzt den Host nicht unter 255. Ein fremdes Werkzeug, das die Symbole über denselben Host durchscheinend macht, würde bei `opacity = 100` überschrieben; das stünde ohnehin im Konflikt mit Tessera. |

P3v12-N1 und R3-7 sind nicht berührt und bleiben offen.

## Geprüft
1. **Fokus auf ein beschäftigtes Fenster:** `Alpha(None)` wartet in der Queue (FIFO je Fenster)
   und wird jede Sekunde wiederholt (Ping 200 ms). Bis dahin bleibt das Fenster mit dem alten
   Alpha-Wert durchscheinend. Vorher wurde es sofort deckend.
2. **Stopp und Neustart über den echten Worker-Thread** (eigener Test): `flush` meldet das
   Fenster, es bleibt bei Alpha 110 und geschichtet. Ein neuer `StyleWorker` übernimmt es mit
   `ResetAlpha`, meldet es weiter, solange es beschäftigt ist, und entschichtet es nach der Antwort.
3. **Simulation:** Fokus während des Hängens, dann Absturz mit und ohne Panic-Hook. Antwort in
   derselben Sitzung samt Fokus weg und zurück. Hängen über zwei Stopps hinweg. Alle grün; mit
   der alten Reihenfolge scheitern drei davon.
4. **Übernahme der Reviewer-Tests:** `worker.rs` (3 Tests, N1 als Test mit echtem Thread),
   `icons.rs` (2 übernommen, der Info-Test zu N6 umgedreht), `sim.rs` (N1-Sitzung) und
   `brightness_tests.rs` (alter Shader per `git show c6b8807`, Randwerte als Fälle).
   `p3v13_info_the_wrap_of_time` wurde nicht übernommen; das ist nach der Textlösung für N2 in
   Ordnung. Der Test mit dem alten Shader wird ohne git oder ohne den Commit stillschweigend
   übersprungen (etwa in einem flachen Klon); das ist vertretbar.
5. **Prüfungen:** `cargo +1.97.0 clippy -p tessera-daemon -p tessera-fx --all-targets -- -D
   warnings` ist sauber. `cargo +1.97.0 test`: daemon-Lib 282 regulär (+5 eigene, 2 ignoriert)
   und alle Integrationstests grün; fx-Lib 232 (16 ignoriert) und alle Integrationstests grün.
   `rustfmt +1.97.0 --edition 2024 --check` meldet für die fünf geänderten `.rs`-Dateien und
   meine Testdatei nichts. `x86_64-pc-windows-gnu` habe ich nicht geprüft.
6. **Eigene Tests** (`review-tests/phase-3-attempt-14.rs`), alle grün:
   `p3v14_ok_alpha_254_left_by_an_instance_is_reset`,
   `p3v14_ok_stop_while_busy_then_next_start_through_the_worker`,
   `p3v14_ok_sim_focused_while_hung_then_crash`, `p3v14_ok_sim_hung_window_answers_in_the_same_session`,
   `p3v14_ok_sim_hung_over_two_stops`.

## Befunde
### Kritisch / Hoch / Mittel
Keine.

### Niedrig
- **P3v14-N1 – Ein beschäftigtes Fenster mit Fokus bleibt bis zur Antwort durchscheinend**
  (`crates/daemon/src/win/worker.rs:352`; Takt `:39`). Antwortet das Fenster beim Fokuswechsel
  nicht binnen 200 ms, bleibt es bis zum nächsten Versuch durchscheinend, also bis zu etwa
  1.2 s, bei längerem Hängen entsprechend länger. Vorher wurde es sofort deckend. Das ist
  kosmetisch und heilt sich selbst; der Kompromiss für N1 ist vertretbar. Besser wären beide
  Vorteile zugleich: Im Fall ohne Antwort sofort Alpha 254 setzen. Das ist optisch deckend und
  ohne Nachricht an das Fenster möglich, und `reset_alpha` erkennt es weiterhin als Tesseras
  (eigener Test `p3v14_ok_alpha_254_left_by_an_instance_is_reset`).
- **P3v14-N2 – Restfenster für den alten N1-Zustand** (`crates/daemon/src/win/worker.rs:360`).
  Nach dem Ping setzt `make_opaque` zuerst Alpha 255 und erst dann den Stil. Hängt das Fenster
  genau dazwischen, blockiert `SetWindowLongPtrW`. Endet Tessera dann (`flush` liefert `None`),
  bleibt das Fenster deckend und geschichtet, und der nächste Start erkennt es nicht mehr. Das
  ist sehr unwahrscheinlich. Der Aufruf ist verzichtbar, weil das Entfernen von
  `WS_EX_LAYERED` die Attribute ohnehin verwirft; alternativ 254 statt 255.
- **P3v14-N3 – Die Grenzen des Helligkeitstests sind lockerer als die Zusage**
  (`crates/fx/src/win/brightness_tests.rs:114`, `:145`). Erlaubt sind ein Verhältnis von 1.6 und
  eine Mindestbewegung von 0.2 Stufen/s (vorher 0.3). Gemessen werden höchstens 1.31 und
  mindestens 1.37 Stufen/s, und CHANGELOG verspricht „etwa ein Viertel“. Ein Rückfall auf 1.5
  bliebe unbemerkt. Vorschlag: Verhältnis höchstens 1.4, Bewegung wieder 0.3. Nebenbei:
  `check_restored` (`crates/daemon/src/manager/sim.rs:2172`) könnte zusätzlich melden, wenn ein
  gelistetes Fenster geschichtet ist, aber Alpha 255 hat. Dann fiele N1 schon beim ersten Stopp
  auf statt erst beim zweiten.

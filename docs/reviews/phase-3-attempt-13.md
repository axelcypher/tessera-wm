# Review Phase 3 – Windows-Daemon (Versuch 13, Nachtrag, kurz: Transparenz ohne bleibendes Layering, Desktop-Symbole auf dem erhöhten Desktop; mitgeprüft Phase 5: nebula-Helligkeit, Phase 10)
**Note: 8.6 / 10** — BESTANDEN (Schwelle 8.5)

Kurzes Review der drei lokalen Commits auf `dev` (`c6b8807..226c6a2`): `51e5c35` (ein Fenster ist
nur noch geschichtet, solange es durchscheinend ist: `make_opaque`, `reset_alpha` in
`crates/daemon/src/win/worker.rs`, Spiegelung in `manager/sim.rs`), `56cd239` (auf dem erhöhten
Desktop trägt der geschichtete `SHELLDLL_DefView` die Deckkraft der Symbole:
`layered_icon_host`, `constant_alpha`, `restore_icon_host` in `crates/common/src/desktop.rs`,
`set_host_alpha` in `crates/daemon/src/win/icons.rs`) und `226c6a2` (die Wolken von `nebula`
kreisen an Ort und Stelle; WARP-Test `crates/fx/src/win/brightness_tests.rs`). Kriterien und
Gewichte wie in Versuch 11. Die Datei `phase-3-attempt-12.md` gibt es schon (Nachprüfung von
P3v11), daher Versuch 13. Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-3-attempt-13.rs`, aufgeteilt in vier Makro-Gruppen. Zum Ausführen habe ich sie
temporär per `include!` an `win/worker.rs`, `win/icons.rs`, `manager/sim.rs` und
`fx/src/win/brightness_tests.rs` angehängt und danach zurückgesetzt. Auch eine Mutation in
`sim.rs` habe ich zurückgesetzt; `git diff` ist leer.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.3 | Die Ursache des Flackerns ist richtig behoben, nach Microsofts Vorgabe (Stil entfernen, neu zeichnen). Fremde Ebenen, Farbschlüssel, zerstörte Fenster und die Reihenfolge der Warteschlange stimmen. Der Symbol-Host ändert nur den Alpha-Wert und schickt Explorer keine Nachricht; Explorer-Reset, Neustart, Desktops ohne geschichteten Host, der Weg „opacity unsupported“ und die Absturzwiederherstellung stimmen. Abzug: Ein Fenster, das beim Stopp nicht antwortet, bleibt auch nach dem nächsten Start geschichtet (N1, Mittel). |
| Feature-Vollständigkeit | 20 % | 9.0 | Alle drei Meldungen sind behandelt: Flackern, dunkler Film hinter den Symbolen und schwankende Helligkeit. Der Auftraggeber hat (b)/(c) auf seinem Rechner bestätigt. Offen bleiben Klick, Ziehen und Umbenennen auf dem erhöhten Desktop; das steht ehrlich in `HANDOFF.md` und `daemon.md`. |
| Testqualität & Abdeckung | 15 % | 8.7 | Die Tests laufen mit echten versteckten Fenstern statt mit Attrappen. Der neue Check in `check_restored` greift: Lässt man das Entschichten in der Simulation weg, schlagen 10 Tests fehl. Auch der Helligkeitstest greift: Der alte Shader liefert 4.34 (Grenze 1.6). Es fehlen der Fall N1 und `scale` unter 1.5 (N3). |
| Performance / geringe Last | 10 % | 8.6 | Der Host-Weg ist billiger als vorher (keine Stiländerung, keine Nachricht an Explorer). Dafür kostet jetzt jeder Fokuswechsel bei aktiver Transparenz zwei Stiländerungen, zwei Pings und ein vollständiges Neuzeichnen samt Kindfenstern (N5). Der Shader rechnet sechs `sin` mehr pro Pixel, das fällt neben `fbm` nicht ins Gewicht. |
| Codequalität | 10 % | 9.0 | Klein, gut kommentiert, `SAFETY` vollständig. `make_opaque` wird von beiden Wegen genutzt. `opacity()` bündelt das Zurücklesen. |
| Dokumentation | 10 % | 8.5 | `daemon.md`, `configuration.md`, `HANDOFF.md` und CHANGELOG sind korrekt und nennen auch den 0.1.0-Rest. Abzüge: ein veralteter Kommentar im Manager (N4), „never jumps“ (N2) und „within a few percent“ (N3) gelten nur eingeschränkt. |

Rechnung: 0.35·8.3 + 0.20·9.0 + 0.15·8.7 + 0.10·8.6 + 0.10·9.0 + 0.10·8.5
= 2.905 + 1.800 + 1.305 + 0.860 + 0.900 + 0.850 = **8.62 ≈ 8.6**

## Status früherer Befunde
Die Änderung berührt keinen offenen Befund. P3v12-N1 (niedrig, Baumfokus nach dem erneuten
Anbieten) und R3-7 bleiben offen.

## Geprüft
1. **Fokuswechsel (`set_alpha`/`make_opaque`):** Der Alpha-Wert geht zuerst auf 255; dabei
   bekommt das Fenster keine Nachricht. Erst nach dem Ping folgen `SetWindowLongPtrW` und
   `RedrawWindow` (nur Invalidieren). Antwortet das Fenster nicht, wartet der Befehl. Er bleibt
   in `layered`, damit der nächste Versuch die Arbeit beendet. Ein späteres `Alpha(Some)` steht
   in der Warteschlange dahinter (FIFO je Fenster). Andere erweiterte Stile bleiben über 20 Zyklen
   erhalten (eigener Test). Fenster, die selbst Ebenen nutzen, werden nie angefasst. Ein
   zerstörtes Fenster ist sofort erledigt.
2. **Absturz und Stopp:** `reset_alpha` übernimmt nur Fenster mit Alpha unter 255. Das schützt
   Programme, die selbst Ebenen nutzen. Die Kehrseite ist N1. Ob Wiederherstellung und
   Fokus-`Alpha(None)` zuerst kommen, ist egal; beide Reihenfolgen enden ohne Ebene (eigener
   Test). Ein UIPI-blockiertes Fenster verhält sich wie vorher bei `Alpha(Some)`.
3. **Simulation:** `Alpha(None)` und `ResetAlpha` spiegeln den Worker, auch die Rückgabe `false`
   bei hängenden Fenstern. Farbschlüssel bildet die Simulation nicht ab; das ist für diese
   Änderung unerheblich.
4. **Symbol-Host:** `layered_icon_host` verlangt einen geschichteten `SHELLDLL_DefView` als
   Elternfenster. Auf anderen Desktops gilt der alte Weg. Wird der Host nachträglich geschichtet,
   entfernt Tessera zuerst die eigene Ebene der Ansicht; wird er wieder schlicht, trägt die
   Ansicht die Deckkraft (eigener Test). Setzt Explorer den Alpha-Wert zurück, liest
   `current_look` ihn richtig zurück, und der nächste Look setzt ihn neu (eigener Test). Bei
   einem Explorer-Neustart wird `host_alpha` verworfen. In der Wiederherstellungsdatei steht
   dafür `layered`, und `restore_icon_view` (nächster Start und `tesserac stop`) macht den Host
   wieder deckend. Beim Weg „unsupported“ wird der Host sofort deckend. Gerät der Zustand
   verloren, während der Host bleibt, und ist der erste Look voll deckend, bleibt der Host
   durchscheinend (siehe N6). Die Tests fassen nur eigene Fenster an, nie den echten Desktop.
5. **nebula:** Die Perioden betragen 27–40 s. Die ganzzahligen Faktoren von `2π/14400` machen
   die Animation bei `speed = 1` über den 4-h-Umbruch stetig; gemessen ändert sich das Bild dort
   um 0.49 Stufen, im Normalbetrieb um 0.48. Die Genauigkeit spät im Zyklus ist unauffällig
   (Verhältnis 1.31 bei t ≈ 13 700 s). Sonst ist nichts im Repo an die alte Animation gebunden:
   `review_p11*` vergleichen jetzt bei Zeit 0, die übrigen Erwähnungen sind Namen, Playlists und
   Kosten.
6. **Prüfungen:** `cargo +1.97.0 clippy -p tessera-common -p tessera-daemon -p tessera-fx
   --all-targets -- -D warnings` ist sauber. `cargo +1.97.0 test` für die drei Crates ist grün:
   common 39, daemon-Lib 276 (2 ignoriert), fx-Lib 231 (16 ignoriert) und alle
   Integrationstests. `rustfmt +1.97.0 --edition 2024 --check` meldet für die neun geänderten
   `.rs`-Dateien nichts. `x86_64-pc-windows-gnu` habe ich nicht geprüft.
7. **Eigene Tests** (`review-tests/phase-3-attempt-13.rs`):
   - grün: `p3v13_ok_unlayering_keeps_the_other_extended_styles`,
     `p3v13_ok_reset_and_focus_in_either_order`, `p3v13_ok_explorer_resets_the_host_alpha`,
     `p3v13_ok_the_host_becomes_layered_and_plain_again`,
     `p3v13_info_lost_state_leaves_the_host_translucent` (N6),
     `p3v13_ok_the_old_nebula_fails_the_guard` (alt: 4.34 / 29.3 %),
     `p3v13_ok_brightness_at_the_edges_of_the_parameters` (N3), `p3v13_info_the_wrap_of_time` (N2);
   - rot: `p3v13_bug_window_unresponsive_at_the_stop_stays_layered_after_the_next_start` und
     `p3v13_bug_sim_window_unresponsive_at_the_stop_stays_layered` (beide N1).

## Befunde
### Kritisch / Hoch
Keine.

### Mittel
- **P3v13-N1 – Ein Fenster, das beim Stopp nicht antwortet, bleibt dauerhaft geschichtet**
  (`crates/daemon/src/win/worker.rs:355`, `:393`; `crates/daemon/src/manager/sim.rs:2168-2170`).
  `make_opaque` setzt Alpha 255, bevor es pingt. Antwortet das Fenster nicht, endet der Prozess
  mit einem deckenden, aber geschichteten Fenster, das in der Wiederherstellungsliste steht. Der
  nächste Start schickt `ResetAlpha`. `reset_alpha` sieht Alpha 255 und hält das Fenster für eines,
  das selbst Ebenen nutzt; die Ebene bleibt. Danach behandelt `set_alpha(Some)` es ebenso: Es
  wird nicht mehr durchscheinend und flackert bei OpenGL/DirectX weiter, bis es geschlossen
  wird. Der Kommentar in `check_restored` verspricht das Gegenteil („listed for the next start“).
  Die Simulation zeigt den Fall in 12 Schritten: „0x100 is still layered“ beim zweiten Stopp.
  Die Zufallssitzungen können ihn im Nachtlauf treffen. Mögliche Lösung: In der
  Wiederherstellungsdatei vermerken, welche Fenster der Worker selbst geschichtet hat (oder die
  beim Flush wartenden), und diese auch bei Alpha 255 entschichten.

### Niedrig
- **P3v13-N2 – „so the animation never jumps“ gilt nur für Vielfache von 0.25**
  (`crates/fx/assets/wallpapers/nebula/shader.hlsl:61-62`). Alle Faktoren sind gerade Zahlen mal
  einer ungeraden Primzahl. Die Lage ist am Umbruch daher nur stetig, wenn `speed` ein Vielfaches
  von 0.25 ist. Bei `speed = 0.3` (erlaubt, Schritt 0.05) springt das Bild alle 4 h um
  17.3 Stufen, normal sind 0.35. Der alte Shader sprang immer, das ist also keine Verschlechterung.
  Den Kommentar einschränken oder `t` vor dem Sinus auf ein Vielfaches der Periode umbrechen.
- **P3v13-N3 – Bei großen Wolken schwankt die Helligkeit noch deutlich; der Test deckt das nicht
  ab** (`crates/fx/src/win/brightness_tests.rs:94`; `CHANGELOG.md:53`; `shader.hlsl:65`). Das
  Verhältnis von hellstem zu dunkelstem Bild beträgt bei `scale = 1.0` 1.47 (Streuung 7.7 %), bei
  `scale = 0.5` 1.86 (10.5 %; das reißt die eigenen Grenzen des Tests). Selbst bei der Einstellung
  des Auftraggebers (1.5) sind es 1.29. „Within a few percent“ beschreibt die Streuung, nicht den
  Ausschlag. Text präzisieren und `scale = 1.0` in den Test aufnehmen, oder die Amplitude der
  Bahnen mit `scale` verkleinern.
- **P3v13-N4 – Veralteter Kommentar im Stopp-Pfad** (`crates/daemon/src/manager.rs:674-675`):
  „The windows stay layered (at full opacity)“ stimmt seit `51e5c35` nicht mehr.
- **P3v13-N5 – Jeder Fokuswechsel schaltet jetzt den Stil zweier Fenster um und zeichnet eines
  komplett neu** (`crates/daemon/src/win/worker.rs:326-332`, `:365-367`). Vorher kostete ein
  Fokuswechsel nur `SetLayeredWindowAttributes`. Ob Chromium-, Electron- oder DirectX-Fenster beim
  Wiedereinschalten der Ebene kurz schwarz oder weiß aufblitzen, ist nicht geprüft. In der
  Checkliste von `HANDOFF.md` fehlt ein Punkt „Transparenz: Fokuswechsel zwischen GPU-Fenstern
  ohne Blitzen, Einstellungs-App flackert nicht mehr“.
- **P3v13-N6 – Verlorener Zustand bei gleichem Host** (`crates/daemon/src/win/icons.rs:351-354`).
  Erzeugt Explorer eine neue Ansicht im selben `SHELLDLL_DefView`, verwirft Tessera `host_alpha`.
  Ist der nächste Look voll deckend (etwa ein Neuladen mit `opacity = 100`), bleibt der Host auf
  Tesseras altem Wert, bis Tessera stoppt. Selten; der Test hält das heutige Verhalten fest.

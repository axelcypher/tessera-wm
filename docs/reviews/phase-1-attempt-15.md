# Review Phase 1 – tessera-core (Versuch 15, Nachtrag: Transparenz-Modi und Rahmen für vordere Fenster)
**Note: 8.8 / 10** — BESTANDEN (Schwelle 8.5)

Nachtrags-Review des Commits `e24ea76` (Stand 28.11.2026): `TransparencyMode` und die neuen
Schlüssel `transparency.mode`, `floating_alpha`, `front_border` und `border.colors.front`
(`settings.rs`), `BorderKind::Front` (`event.rs`), `apply_decorations`, `is_untiled` und
`windows_in_front` (`wm/mod.rs`), sieben Tests in `wm/tests_transparency.rs`, die Prüfungen in
`config/src/validate.rs`, die Vorlage `tessera.toml`, die Texte der Einstellungs-App, Schema,
`docs/configuration.md` und CHANGELOG. Mitgeprüft ist der Daemon-Teil (Phase 3):
Rahmenfarbe und Overlay-Zweig in `daemon/src/win/platform.rs`. Kriterien und Gewichte wie in
Versuch 13. Am Produktcode habe ich nichts geändert. Meine Tests liegen in
`review-tests/phase-1-attempt-15.rs`; zum Ausführen habe ich sie vorübergehend am Ende von
`wm/tests_transparency.rs` eingehängt und die Einhängung danach wieder entfernt.

## Bewertung nach Kriterien
| Kriterium | Gewicht | Teilnote | Begründung |
|---|---|---|---|
| Korrektheit & Robustheit | 35 % | 8.6 | Die drei Modi und der Zusatzrahmen tun, was beschrieben ist. Entscheidungen werden nach Fokuswechsel, Drag, Minimieren, `toggle-float`, `toggle-tiling`, Stack, Monocle und Einstellungsänderungen neu berechnet. Beim Beenden wird alles zurückgesetzt. Abzug vor allem für N1: Ein nativ maximiertes gekacheltes Fenster wird in der Größe seiner Kachel geschätzt, also gerade in einem häufigen Fall falsch. Kleinere Abzüge für N2 und N3. |
| Feature-Vollständigkeit vs. komorebi | 20 % | 9.0 | komorebi kennt nur eine einheitliche Transparenz. Die drei Modi plus der Rahmen sind wie gewünscht umschaltbar bzw. zusätzlich aktivierbar, und das Standardverhalten ist unverändert. |
| Testqualität & Abdeckung | 15 % | 8.6 | Die sieben Tests decken die Modi, always-on-top, Regeln, Minimieren, Overlay, Einstellungswechsel und das Beenden ab. Es fehlen: nativ maximierte Fenster, Sticky/Scratchpad/Workspaces ohne Tiling im Modus `floating`, mehrere Monitore, Stack und Monocle und Fenster ohne Fokus-Historie. Meine Nachträge dazu sind grün. |
| Performance / geringe Last | 10 % | 9.2 | Die Z-Schätzung läuft nur, wenn `overlap` oder `front_border` aktiv ist. Sie kostet O(V²) Schnittproben plus ein `locate` je sichtbarem Fenster, bei üblichen Fensterzahlen also vernachlässigbar. Es gibt keine zusätzlichen Fenster und keine Timer. Effekte werden nur bei Änderungen erzeugt. |
| Codequalität | 10 % | 9.0 | Klein, gut kommentiert und mit klarer Rangfolge im Tupel. Der Overlay-Zweig im Daemon ist doppelt abgesichert (Kern und Plattform). |
| Dokumentation | 10 % | 8.7 | `configuration.md`, Schema, Vorlage und CHANGELOG (mit Hinweis auf 0.5.0) sind vollständig. Abzug: Dass `front_border` `transparency.enabled` braucht, steht nirgends (N4). Der Gleichstand bei Fenstern ohne Fokus und die Grenzen bei maximierten Fenstern und beim Minimieren als Ausblendart fehlen. |

Rechnung: 0.35·8.6 + 0.20·9.0 + 0.15·8.6 + 0.10·9.2 + 0.10·9.0 + 0.10·8.7
= 3.010 + 1.800 + 1.290 + 0.920 + 0.900 + 0.870 = **8.79 ≈ 8.8**

## Status früherer Befunde
Die Befunde P1v14-N1 und N2 sowie P1v13-N1 bis N3 sind von dieser Änderung nicht berührt.

## Geprüft
1. **Modi in `apply_decorations`** (`wm/mod.rs:1793-1872`): `uniform` entspricht genau dem
   bisherigen Ausdruck. `overlap` lässt Fenster aus `in_front` deckend. `floating` gibt
   ungekachelten Fenstern `floating_alpha`; der Wert `255` ergibt `None`, das Fenster wird also
   nicht geschichtet. Regeln mit `transparency = false`, minimierte, versteckte, fokussierte und
   Vollbild-Fenster bleiben in allen Modi deckend. `is_untiled` zählt Floating, Sticky,
   Scratchpad und Workspaces mit `tiling = false`
   (`p1v15_floating_mode_covers_sticky_scratchpad_and_untiled_workspaces`,
   `p1v15_toggle_float_reevaluates_the_floating_mode`).
2. **Z-Schätzung** (`wm/mod.rs:1886-1916`): Der Rang ist (topmost, Platz in der
   Fokus-Historie, ungekachelt). Weil die Historie eindeutige Plätze hat, entscheidet
   „ungekachelt“ nur zwischen Fenstern ohne Fokus-Historie. `note_focus` läuft in `on_focused`,
   in `focus_location_of` und in `apply_focus`, dort aber nur, wenn eine Fokusanfrage ansteht,
   also nicht bei jedem Reconcile. Die Anfrage erzeugt ein `Effect::Focus`, sofern das Fenster
   nicht schon vorne ist. Das passt zu Windows, das ein aktiviertes Fenster nach vorne holt.
   `apply_focus` läuft vor `apply_decorations`, das gerade fokussierte Fenster zählt also schon
   mit. Positionen setzt der Daemon mit `SWP_NOZORDER` (`platform.rs:95`), Tessera selbst
   verändert die Z-Reihenfolge dabei nicht. Always-on-top-Fenster ordnen sich untereinander nach
   dem Fokus (`p1v15_always_on_top_windows_rank_by_focus_among_themselves`). Fenster auf anderen
   Monitoren überlappen nicht (`p1v15_windows_on_another_monitor_do_not_overlap`). Verdeckte
   Stack-Fenster und Fenster, die Monocle verbirgt, zählen nicht; nach `toggle-monocle` liegt das
   schwebende Fenster richtig hinter dem zuletzt fokussierten Monocle-Fenster
   (`p1v15_hidden_stack_windows_and_monocle_do_not_count`). Geparkte und minimierte Fenster sind
   nicht im Baum und damit nicht in `visible`.
3. **Neuberechnung:** Fokuswechsel, `MoveResizeEnded`, Minimieren und Wiederherstellen,
   Befehle und `update_settings` setzen `dirty`; Einstellungsänderungen erzwingen zusätzlich
   `force_decorations`. Nach einem Wechsel von `overlap` auf `uniform` und nach dem Abschalten
   stimmen die Alphawerte (`p1v15_turning_overlap_off_restores_uniform_alpha`). Bewegt eine
   Anwendung oder die Tastatur (Win+Pfeil) ein ungekacheltes Fenster, erfährt der Kern davon
   nichts (N3).
4. **Wiederherstellung:** `shutdown_effects` setzt Alpha und Rahmen aller Fenster in
   `alpha_state`/`border_state` zurück, auch `Front`
   (`p1v15_shutdown_restores_front_borders`). Nach einem Absturz stellt die Recovery-Datei die
   Transparenz wie bisher wieder her. Die DWM-Rahmenfarbe wird dort, wie schon bei `Unfocused`,
   nicht verfolgt; das bestand schon vorher und ist keine Folge dieser Änderung.
5. **Daemon/Overlay:** `border_color` bildet `Front` auf `colors.front` ab. Im Overlay-Zweig
   wird `Front` wie `Unfocused` versteckt. Der Kern sendet `Front` ohnehin nur bei
   `implementation = "system"`, und `validate.rs` warnt bei `front_border` zusammen mit Overlay.
   Unter Windows 10 (`E_INVALIDARG`) greift die vorhandene Abschaltung.
6. **Konfiguration:** Ein unbekannter Modus (`"blur"`) wird abgelehnt. Die Warnung zu
   `floating_alpha < 30` kommt nur im Modus `floating`. Schema, Vorlage und Texte der
   Einstellungs-App sind ergänzt, der Schema-Test (BLESS-Vergleich) ist grün.
7. **Prüfungen:** `cargo fmt --all -- --check`, `cargo clippy -q -p tessera-core -p
   tessera-config --all-targets -- -D warnings` und `cargo clippy -q -p tessera-daemon --target
   x86_64-pc-windows-gnu --all-targets -- -D warnings` sind grün, ebenso die Tests von
   `tessera-core` (455 + 1 ignoriert), `tessera-config` (299) und `tessera-settings`. Meine
   neun Tests sind grün; die beiden `p1v15_finding_*`-Tests halten das Verhalten aus N1 und N2
   fest.

## Befunde
### Kritisch / Hoch
Keine.

### Mittel
- **P1v15-N1 – Ein nativ maximiertes gekacheltes Fenster wird in der Größe seiner Kachel
  geschätzt** (`crates/core/src/wm/mod.rs:1900`, über `window_rect` in
  `crates/core/src/wm/mod.rs:811-813`). `window_rect` bevorzugt `applied`, also die zuletzt
  gesetzte Kachel. Für den Halter von `ws.maximized` bleibt dieser Eintrag beim Maximieren
  stehen (`sync_maximized` markiert nur). Damit überdeckt das maximierte Fenster in der Schätzung
  nur seine Kachel, obwohl es den ganzen Monitor bedeckt. Die übrigen Kacheln bleiben dahinter
  sichtbar (sie sind in `visible`). Beispiel: Kacheln `a` und `b`, `a` wird maximiert, danach
  geht der Fokus an ein schwebendes Fenster oder an den anderen Monitor. Dann gilt `a` als „vor
  nichts“: Im Modus `overlap` wird `a` transparent und `b` scheint durch, also genau das
  gemeldete Problem. `front_border` färbt `a` nicht
  (`p1v15_finding_native_maximized_tiled_window_counts_at_its_tile`). Vorschlag: In
  `windows_in_front` für Marker-Halter (`ws.maximized`) und maximierte Fenster `m.info.rect`
  (oder die Monitorfläche) statt `applied` nehmen; dazu ein Test.

### Niedrig
- **P1v15-N2 – Gleichstand bei Fenstern ohne Fokus-Historie** (`crates/core/src/wm/mod.rs:1903-1904`;
  Doku `docs/configuration.md:531-532`). Zwei überlappende ungekachelte Fenster, die nie den
  Fokus hatten, haben denselben Rang. Das sind etwa Fenster, die beim Start von Tessera schon
  offen sind, oder solche, die eine Anwendung im Hintergrund öffnet. Keines zählt dann als vorne,
  beide bekommen im Modus `overlap` `alpha` und scheinen durcheinander durch
  (`p1v15_finding_never_focused_floating_windows_tie`). Der Code-Kommentar nennt das („side by
  side“), die Nutzerdoku nicht. Vorschlag: den Gleichstand nach der Reihenfolge brechen, in der
  Tessera die Fenster übernommen hat (später übernommen = weiter oben), oder die Grenze
  dokumentieren.
- **P1v15-N3 – Die Schätzung nutzt veraltete Rechtecke und Flags** (`crates/daemon/src/manager.rs:1130-1145`,
  verwendet in `crates/core/src/wm/mod.rs:1900-1904`). Der Daemon meldet `LocationChanged` nur,
  wenn sich maximiert oder Vollbild ändert. Verschiebt eine Anwendung oder die Tastatur
  (Win+Pfeil) ein schwebendes Fenster oder ein Fenster eines Workspaces ohne Tiling, rechnet der
  Kern mit dem alten Rechteck weiter, bis ein Ereignis mit `WindowInfo` für dieses Fenster kommt
  (z. B. sein nächster Fokus). Gleiches gilt für ein zur Laufzeit umgeschaltetes Always-on-top.
  Die Folge sind falsch deckende oder falsch transparente Fenster, bis zum nächsten Fokuswechsel
  auf sie. Vorschlag: die Grenze dokumentieren oder bei aktivem `overlap`/`front_border` auch
  Ortswechsel ungekachelter Fenster melden (Rechteck vergleichen, wie schon für die Flags).
- **P1v15-N4 – `front_border` braucht `transparency.enabled`, das steht nirgends**
  (`crates/core/src/wm/mod.rs:1798-1799`; `docs/configuration.md:518` und `:537-540`;
  `crates/config/src/validate.rs:543`). Der Rahmen wird nur bei eingeschalteter Transparenz
  gezeichnet (so auch der Test `front_border_marks_unfocused_windows_in_front`). Doku und
  Einstellungs-App nennen nur `border.enabled` und `implementation = "system"`. `validate.rs`
  warnt weder bei `front_border` mit `transparency.enabled = false` noch bei
  `border.enabled = false`. Wer nur den Rahmen ohne Transparenz will, bekommt stillschweigend
  nichts. Vorschlag: dokumentieren und eine Warnung ergänzen, oder `front_border` unabhängig von
  `transparency.enabled` machen.
- **P1v15-N5 – Minimieren als Ausblendart ändert die Z-Reihenfolge ohne Fokus**
  (`crates/daemon/src/win/platform.rs:153`; Doku `docs/configuration.md:532`). Mit
  `window_hiding = "minimize"` stellt Tessera beim Workspace-Wechsel die Fenster mit
  `SW_SHOWNOACTIVATE` wieder her. Nach meinem Verständnis des Windows-Verhaltens kommt ein
  wiederhergestelltes Fenster dabei nach oben in der Z-Reihenfolge, und zwar in der Reihenfolge
  der Effekte, nicht in der Fokusreihenfolge. Unter Linux lässt sich das nicht prüfen. Die Doku
  nennt als Grenze nur Fenster, die „eine Anwendung“ ohne Aktivierung hebt. Vorschlag: die
  Grenze für `window_hiding = "minimize"` in der Doku ergänzen.
